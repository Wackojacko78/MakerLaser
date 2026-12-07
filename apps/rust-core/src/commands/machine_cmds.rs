//! Machine connection, manual control and job execution.
//!
//! Safety rules enforced here (in addition to the pre-flight checks done when generating):
//! * nothing moves unless a machine or the simulator has been explicitly connected;
//! * a job only starts from the exact G-code the user previewed (fingerprint match);
//! * only one job can run at a time;
//! * manual motion is refused while a job is running (the controller is busy);
//! * Pause/Resume/Stop use the real-time channel, so they work mid-job.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use makerlaser_common::machine::{ConnectionKind, ConnectionSettings};
use makerlaser_common::project::{JobOrigin, StartFrom};
use makerlaser_common::{BoundingBox, MachineProfile, ProjectFile};
use makerlaser_machine::{
    AvailablePort, GrblController, GrblStatus, JobEvent, MachineError, MachineState, NetProtocol,
    Simulator,
};
use serde::Serialize;
use tauri::{Emitter, State};

use crate::console::{changes_machine_coordinates, check_console_line};
use crate::placement::{frame_laser_s, frame_outline_program, place_program, Placement};
use crate::prepared::PreparedJob;
use crate::state::{fingerprint, lock, AppState, POISONED};

const FRAME_FEED_MM_MIN: f64 = 3000.0;
const MAX_JOG_MM: f64 = 1000.0;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum JobEventPayload {
    Progress { done: usize, total: usize },
    Message { text: String },
    Paused,
    Resumed,
    Completed,
    Aborted,
    Failed { message: String },
}

impl From<JobEvent<'_>> for JobEventPayload {
    fn from(event: JobEvent<'_>) -> Self {
        match event {
            JobEvent::Progress { done, total } => JobEventPayload::Progress { done, total },
            JobEvent::Message(text) => JobEventPayload::Message {
                text: text.to_string(),
            },
            JobEvent::Paused => JobEventPayload::Paused,
            JobEvent::Resumed => JobEventPayload::Resumed,
            JobEvent::Completed => JobEventPayload::Completed,
            JobEvent::Aborted => JobEventPayload::Aborted,
        }
    }
}

fn is_running(state: &AppState) -> bool {
    state.job_running.load(Ordering::SeqCst)
}

/// The placement for Start From "Current position" or "User origin", or `None` for "Absolute".
/// The anchor is the job origin (one of the nine points of the artwork's box) in machine
/// coordinates, the same coordinates the previewed G-code uses.
pub(crate) fn relative_placement(
    state: &AppState,
    project: &ProjectFile,
) -> Result<Option<Placement>, String> {
    let start_from = project.settings.start_from;
    if !start_from.is_relative() {
        return Ok(None);
    }
    let extent = project.job_extent().ok_or_else(|| {
        "Nothing to place: no visible artwork is assigned to an enabled layer.".to_string()
    })?;
    relative_placement_for(
        state,
        start_from,
        project.settings.job_origin,
        &extent,
        &project.machine,
    )
}

/// Resolves the physical placement from a job's saved settings and extent. Callers run this
/// when Frame or Start is invoked, not when a job is prepared.
pub(crate) fn relative_placement_for(
    state: &AppState,
    start_from: StartFrom,
    job_origin: JobOrigin,
    extent: &BoundingBox,
    machine: &MachineProfile,
) -> Result<Option<Placement>, String> {
    if !start_from.is_relative() {
        return Ok(None);
    }
    let anchor = machine.workspace_to_machine(job_origin.anchor(extent));
    if !anchor.is_finite() {
        return Err("The job anchor is not a valid position.".to_string());
    }
    let user_origin = if start_from.uses_user_origin() {
        let stored = *state.user_origin.lock().map_err(|_| POISONED.to_string())?;
        Some(stored.ok_or_else(|| {
            "Start From is User origin, but no user origin is set. Jog the head to where the job should start, then press Set user origin in the Machine window."
                .to_string()
        })?)
    } else {
        None
    };
    Ok(Some(Placement {
        anchor: (anchor.x, anchor.y),
        user_origin,
    }))
}

/// The previewed job's rectangle in machine coordinates.
pub(crate) fn frame_rectangle(
    machine: &MachineProfile,
    extent: &BoundingBox,
) -> ((f64, f64), (f64, f64)) {
    let a = machine.workspace_to_machine(extent.min);
    let b = machine.workspace_to_machine(extent.max);
    ((a.x.min(b.x), a.y.min(b.y)), (a.x.max(b.x), a.y.max(b.y)))
}

#[derive(Debug)]
pub(crate) struct PreparedFramePlan {
    pub min: (f64, f64),
    pub max: (f64, f64),
    pub feed_mm_min: f64,
    pub relative: Option<Placement>,
}

/// The Frame operation for exactly the prepared snapshot. It never reads the current project.
pub(crate) fn prepared_frame_plan(
    state: &AppState,
    prepared: &PreparedJob,
) -> Result<PreparedFramePlan, String> {
    let extent = prepared.extent();
    if !extent.fits_within(
        &prepared.machine().bed_bounds(),
        makerlaser_project::BOUNDS_TOLERANCE_MM,
    ) {
        return Err(
            "The prepared artwork reaches outside the machine bed; prepare the job again."
                .to_string(),
        );
    }
    let (min, max) = frame_rectangle(prepared.machine(), extent);
    if ![min.0, min.1, max.0, max.1]
        .iter()
        .all(|value| value.is_finite())
    {
        return Err("The job bounds are not valid positions.".to_string());
    }
    Ok(PreparedFramePlan {
        min,
        max,
        feed_mm_min: FRAME_FEED_MM_MIN.min(prepared.machine().max_feed_rate_mm_min),
        relative: relative_placement_for(
            state,
            prepared.start_from(),
            prepared.job_origin(),
            extent,
            prepared.machine(),
        )?,
    })
}

/// The Start plan for exactly the prepared snapshot, with physical placement resolved now.
pub(crate) fn prepared_start_plan(
    state: &AppState,
    prepared: &PreparedJob,
) -> Result<(Vec<String>, Option<Placement>), String> {
    if !prepared.safety().is_safe_to_run() {
        return Err(format!(
            "Safety check failed: {}",
            prepared.safety().errors.join(" ")
        ));
    }
    if !prepared.extent().fits_within(
        &prepared.machine().bed_bounds(),
        makerlaser_project::BOUNDS_TOLERANCE_MM,
    ) {
        return Err(
            "The prepared artwork reaches outside the machine bed; prepare the job again."
                .to_string(),
        );
    }
    let relative = relative_placement_for(
        state,
        prepared.start_from(),
        prepared.job_origin(),
        prepared.extent(),
        prepared.machine(),
    )?;
    Ok((prepared.lines().to_vec(), relative))
}

/// The box desktop Machine Frame has always traced: visible objects on enabled layers only.
fn frame_extent(project: &ProjectFile) -> Option<BoundingBox> {
    project
        .objects
        .iter()
        .filter(|o| o.visible)
        .filter(|o| {
            o.layer_id
                .and_then(|id| project.find_layer(id))
                .map(|l| l.enabled)
                .unwrap_or(false)
        })
        .filter_map(|o| o.world_bounding_box())
        .reduce(|a, b| a.union(&b))
}

/// Clears `job_running` when the job thread ends, even if it panics.
struct RunningGuard(Arc<AtomicBool>);

impl Drop for RunningGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[tauri::command(async)]
pub fn list_serial_ports() -> Result<Vec<AvailablePort>, String> {
    makerlaser_machine::list_available_ports().map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn machine_connect(
    state: State<'_, AppState>,
    port: String,
    baud: u32,
    simulate: bool,
) -> Result<(), String> {
    connect_machine(&state, port, baud, simulate)
}

pub(crate) fn connect_machine(
    state: &AppState,
    port: String,
    baud: u32,
    simulate: bool,
) -> Result<(), String> {
    if is_running(state) {
        return Err("A job is running. Stop it before reconnecting.".to_string());
    }
    // A machine set to WebSocket or Telnet connects over the network; `port` and `baud` are
    // then not used. The simulator ignores the machine's connection setting.
    let network: Option<ConnectionSettings> = if simulate {
        None
    } else {
        lock(&state.project)?
            .machine
            .connection
            .clone()
            .filter(ConnectionSettings::is_network)
    };
    if let Some(c) = &network {
        let problems = c.problems();
        if !problems.is_empty() {
            return Err(problems.join(" "));
        }
    }
    let mut controller = state.controller()?;
    // Checked while the controller lock is held, and after the slow address parsing above, so a
    // discovery start cannot slip in between this check and the actual connect. Discovery claims
    // its slot before probing, and its blocker fails while this lock is held.
    if state.discovery_active() {
        return Err(
            "A network search is running. Wait for it to finish or cancel it before connecting."
                .to_string(),
        );
    }
    if controller.is_connected() {
        return Err("Already connected. Disconnect first.".to_string());
    }
    let next: Box<dyn makerlaser_machine::Controller> = if simulate {
        let mut sim = Simulator::new();
        makerlaser_machine::Controller::connect(&mut sim, &port, baud)
            .map_err(|e| e.to_string())?;
        Box::new(sim)
    } else if let Some(c) = &network {
        let protocol = match c.kind {
            ConnectionKind::Telnet => NetProtocol::Telnet,
            _ => NetProtocol::WebSocket,
        };
        let mut grbl = GrblController::new();
        grbl.connect_network(protocol, c.host.trim(), c.port)
            .map_err(|e| e.to_string())?;
        Box::new(grbl)
    } else {
        if !(300..=4_000_000).contains(&baud) {
            return Err("Choose a valid baud rate (GRBL normally uses 115200).".to_string());
        }
        let mut grbl = GrblController::new();
        makerlaser_machine::Controller::connect(&mut grbl, &port, baud)
            .map_err(|e| e.to_string())?;
        Box::new(grbl)
    };
    *lock(&state.realtime)? = next.realtime_handle();
    *controller = next;
    state.clear_user_origin();
    Ok(())
}

#[tauri::command(async)]
pub fn machine_disconnect(state: State<'_, AppState>) -> Result<(), String> {
    disconnect_machine(&state)
}

pub(crate) fn disconnect_machine(state: &AppState) -> Result<(), String> {
    if is_running(state) {
        return Err("A job is running. Stop it before disconnecting.".to_string());
    }
    let mut controller = state.controller()?;
    controller.disconnect().map_err(|e| e.to_string())?;
    *lock(&state.realtime)? = None;
    state.clear_user_origin();
    Ok(())
}

#[tauri::command(async)]
pub fn machine_is_connected(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.controller()?.is_connected())
}

#[tauri::command(async)]
pub fn machine_status(state: State<'_, AppState>) -> Result<GrblStatus, String> {
    let mut controller = state.controller()?;
    controller.query_status().map_err(|e| e.to_string())
}

pub(crate) fn validate_jog_values(dx: f64, dy: f64, feed: f64) -> Result<(), String> {
    if !(dx.is_finite() && dy.is_finite() && feed.is_finite()) || feed <= 0.0 {
        return Err("Invalid jog request.".to_string());
    }
    if dx.abs() > MAX_JOG_MM || dy.abs() > MAX_JOG_MM {
        return Err(format!(
            "Jog distance is limited to {MAX_JOG_MM:.0} mm per move."
        ));
    }
    Ok(())
}

/// Jog using a specific machine profile. The desktop uses the current project; the Send to
/// Laser API uses the prepared snapshot so it cannot pick up unrelated project edits.
pub(crate) fn jog_machine_with(
    state: &AppState,
    machine: &MachineProfile,
    dx: f64,
    dy: f64,
    feed: f64,
) -> Result<(), String> {
    validate_jog_values(dx, dy, feed)?;
    let (mdx, mdy) = machine.workspace_delta_to_machine(dx, dy);
    let mut controller = state.controller()?;
    controller
        .jog(mdx, mdy, feed.min(machine.max_feed_rate_mm_min))
        .map_err(|e| e.to_string())
}

/// Jog in *screen* directions (Y-down workspace deltas, in mm): "up" is negative `dy`.
#[tauri::command(async)]
pub fn machine_jog(state: State<'_, AppState>, dx: f64, dy: f64, feed: f64) -> Result<(), String> {
    let machine = lock(&state.project)?.machine.clone();
    jog_machine_with(&state, &machine, dx, dy, feed)
}

#[tauri::command(async)]
pub fn machine_home(state: State<'_, AppState>) -> Result<(), String> {
    let mut controller = state.controller()?;
    controller.home().map_err(|e| e.to_string())
}

/// The controller's state read back after `$X`.
///
/// `state` is `None` when the unlock command was accepted but the follow-up status query
/// failed. Callers must then say that the command was sent, never that the machine is ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UnlockReport {
    pub state: Option<MachineState>,
}

/// Clears a FluidNC/GRBL alarm lock through the one controller connection and reads the state
/// back. `$X` only clears a lock: this never jogs, frames, starts or resumes a program, and it
/// never switches the laser on. A running job owns the controller, so unlock is refused then.
pub(crate) fn unlock_machine(state: &AppState) -> Result<UnlockReport, String> {
    if is_running(state) {
        return Err("A job is running. Stop it before unlocking the machine.".to_string());
    }
    let mut controller = state.controller()?;
    if !controller.is_connected() {
        return Err("No machine or simulator is connected.".to_string());
    }
    controller.unlock().map_err(|e| e.to_string())?;
    // `$X` waits for the controller's own ok/error reply. The status read afterwards is what
    // says whether the lock really cleared; without it the result is only "sent".
    let state = controller.query_status().ok().map(|status| status.state);
    Ok(UnlockReport { state })
}

#[tauri::command(async)]
pub fn machine_unlock(state: State<'_, AppState>) -> Result<(), String> {
    unlock_machine(&state).map(|_| ())
}

#[tauri::command(async)]
pub fn machine_set_origin(state: State<'_, AppState>) -> Result<(), String> {
    let mut controller = state.controller()?;
    controller.set_origin().map_err(|e| e.to_string())
}

/// Remembers where the head is now (machine position) as the User origin for Start From.
#[tauri::command(async)]
pub fn machine_set_user_origin(state: State<'_, AppState>) -> Result<(f64, f64), String> {
    if is_running(&state) {
        return Err("A job is running. Stop it before setting the user origin.".to_string());
    }
    let mut controller = state.controller()?;
    let status = controller.query_status().map_err(|e| e.to_string())?;
    if format!("{:?}", status.state) == "Alarm" {
        return Err(
            "The machine is in an alarm state. Unlock it and check where the head is first."
                .to_string(),
        );
    }
    if !status.is_machine_position {
        return Err(
            "The controller reports work position instead of machine position (GRBL setting $10), so the user origin cannot be stored reliably. Set $10=1 and try again."
                .to_string(),
        );
    }
    let origin = (status.position.x, status.position.y);
    if !(origin.0.is_finite() && origin.1.is_finite()) {
        return Err("The controller reported an invalid position.".to_string());
    }
    *state.user_origin.lock().map_err(|_| POISONED.to_string())? = Some(origin);
    Ok(origin)
}

#[tauri::command(async)]
pub fn machine_user_origin(state: State<'_, AppState>) -> Result<Option<(f64, f64)>, String> {
    Ok(*state.user_origin.lock().map_err(|_| POISONED.to_string())?)
}

#[tauri::command(async)]
pub fn machine_clear_user_origin(state: State<'_, AppState>) -> Result<(), String> {
    state.clear_user_origin();
    Ok(())
}

/// Traces the outline of the job. The laser is off unless `laser_percent` is given: then it is on
/// at that low power (at most `FRAME_LASER_MAX_PERCENT`) for the trace, so the outline can be seen
/// on the material. Refuses an empty job or one outside the bed.
#[tauri::command(async)]
pub fn machine_frame(state: State<'_, AppState>, laser_percent: Option<f64>) -> Result<(), String> {
    let (min, max, feed, relative, laser_s) = {
        let project = lock(&state.project)?;
        let extent = frame_extent(&project).ok_or_else(|| {
            "Nothing to frame: no visible artwork is assigned to an enabled layer.".to_string()
        })?;
        if !extent.fits_within(
            &project.machine.bed_bounds(),
            makerlaser_project::BOUNDS_TOLERANCE_MM,
        ) {
            return Err(
                "The artwork reaches outside the machine bed; move it inside before framing."
                    .to_string(),
            );
        }
        let (min, max) = frame_rectangle(&project.machine, &extent);
        (
            min,
            max,
            FRAME_FEED_MM_MIN.min(project.machine.max_feed_rate_mm_min),
            relative_placement(&state, &project)?,
            laser_percent
                .map(|percent| frame_laser_s(percent, project.machine.max_spindle_value))
                .transpose()?,
        )
    };
    run_frame(&state, min, max, feed, relative, laser_s)
}

pub(crate) fn run_frame(
    state: &AppState,
    min: (f64, f64),
    max: (f64, f64),
    feed_mm_min: f64,
    relative: Option<Placement>,
    laser_s: Option<u32>,
) -> Result<(), String> {
    // Every frame is a short program run like a job, whether or not the laser is on. Streaming
    // waits for the controller to report Idle after the last move, so Frame cannot return while
    // FluidNC is still in Run. The direct controller frame only waited for each line's `ok`,
    // which is sent when the move is queued, not when it has finished.
    //
    // The program builder inserts M4 only for a laser-on frame and always ends with M5. An
    // abort or an error soft-resets the controller, which switches the laser off.
    let lines = frame_outline_program(min, max, feed_mm_min, relative.as_ref(), laser_s)?;
    let mut controller = state.controller()?;
    let control = state.job_control.clone();
    control.reset();
    let started = std::time::Instant::now();
    log::debug!(
        "frame: starting {} lines (laser_s={laser_s:?}, relative={})",
        lines.len(),
        relative.is_some()
    );
    let outcome = controller.run_program(&lines, &control, &mut |_| {});
    log::debug!(
        "frame: request finished after {} ms ({})",
        started.elapsed().as_millis(),
        if outcome.is_ok() {
            "ok".to_string()
        } else {
            format!("{:?}", outcome.as_ref().err())
        }
    );
    if outcome.is_err() {
        // The controller was reset: a remembered machine position may no longer be valid.
        state.clear_user_origin();
    }
    outcome.map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn machine_start(app: tauri::AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    // Everything is verified before the job thread is spawned.
    let (lines, relative) = {
        let generated = lock(&state.generated)?;
        let job = generated
            .as_ref()
            .ok_or_else(|| "Generate the toolpath first.".to_string())?;
        if !job.safety.is_safe_to_run() {
            return Err(format!(
                "Safety check failed: {}",
                job.safety.errors.join(" ")
            ));
        }
        let project = lock(&state.project)?;
        let current = fingerprint(&project);
        if current != job.fingerprint {
            return Err(
                "The project changed after the G-code was generated. Generate and preview again."
                    .to_string(),
            );
        }
        let relative = relative_placement(&state, &project)?;
        (job.lines.clone(), relative)
    };
    run_job(app, &state, lines, relative)
}

fn begin_running(state: &AppState) -> Result<RunningGuard, String> {
    if state
        .job_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("A job is already running.".to_string());
    }
    state.job_control.reset();
    Ok(RunningGuard(state.job_running.clone()))
}

pub(crate) fn run_job(
    app: tauri::AppHandle,
    state: &AppState,
    lines: Vec<String>,
    relative: Option<Placement>,
) -> Result<(), String> {
    run_job_with(state, lines, relative, move |event| {
        let _ = app.emit("job-event", event);
    })
}

pub(crate) fn run_job_with<F>(
    state: &AppState,
    lines: Vec<String>,
    relative: Option<Placement>,
    emit: F,
) -> Result<(), String>
where
    F: Fn(JobEventPayload) + Send + 'static,
{
    // Every run clears a stale G92 offset; the relative modes also place the job around the head.
    let lines = place_program(&lines, relative.as_ref())?;

    {
        let controller = state.controller()?;
        if !controller.is_connected() {
            return Err("No machine or simulator is connected.".to_string());
        }
    }

    let running = begin_running(state)?;

    let controller = state.controller.clone();
    let control = state.job_control.clone();
    let user_origin = state.user_origin.clone();

    std::thread::spawn(move || {
        let _running = running;
        let outcome = match controller.lock() {
            Ok(mut c) => c.run_program(&lines, &control, &mut |event| {
                emit(JobEventPayload::from(event));
            }),
            Err(_) => Err(MachineError::InternalState(
                "controller lock poisoned".into(),
            )),
        };
        match outcome {
            Ok(()) | Err(MachineError::Aborted) => {} // Completed / Aborted emitted already
            Err(e) => {
                // The controller was reset: a remembered machine position may no longer be valid.
                if let Ok(mut origin) = user_origin.lock() {
                    *origin = None;
                }
                emit(JobEventPayload::Failed {
                    message: e.to_string(),
                });
            }
        }
    });
    Ok(())
}

/// Runs exactly the prepared snapshot. Used by the authenticated Send to Laser API.
pub(crate) fn run_prepared_job(
    state: &AppState,
    prepared: &PreparedJob,
    app: Option<tauri::AppHandle>,
) -> Result<(), String> {
    let (lines, relative) = prepared_start_plan(state, prepared)?;
    match app {
        Some(app) => run_job_with(state, lines, relative, move |event| {
            let _ = app.emit("job-event", event);
        }),
        None => run_job_with(state, lines, relative, |_| {}),
    }
}

fn realtime(state: &AppState) -> Result<Arc<dyn makerlaser_machine::RealtimeControl>, String> {
    lock(&state.realtime)?
        .clone()
        .ok_or_else(|| "No machine or simulator is connected.".to_string())
}

#[tauri::command(async)]
pub fn machine_pause(state: State<'_, AppState>) -> Result<(), String> {
    // Pause (feed hold) belongs to a running job. A frame has nothing to resume, and one with the
    // laser on is ended with STOP, which switches the laser off.
    if !is_running(&state) {
        return Err("There is no running job to pause. Use STOP to end a frame.".to_string());
    }
    realtime(&state)?.pause().map_err(|e| e.to_string())?;
    state.job_control.request_pause();
    Ok(())
}

#[tauri::command(async)]
pub fn machine_resume(state: State<'_, AppState>) -> Result<(), String> {
    realtime(&state)?.resume().map_err(|e| e.to_string())?;
    state.job_control.request_resume();
    Ok(())
}

/// Sends one typed command to the controller (the console box) and returns what it printed in
/// reply, for example the settings list for `$$`. Only with a real machine connected and no job
/// running. The line is checked first (see `console.rs`): one plain line, no real-time characters,
/// nothing that switches the laser on.
#[tauri::command(async)]
pub fn machine_send(state: State<'_, AppState>, line: String) -> Result<Vec<String>, String> {
    let line = check_console_line(&line)?;
    if is_running(&state) {
        return Err(
            "A job is running. Use Pause or STOP; commands can be sent when it has finished."
                .to_string(),
        );
    }
    let mut controller = state.controller()?;
    if !controller.is_connected() {
        return Err("No machine or simulator is connected.".to_string());
    }
    // STOP asks the job control to abort, which also ends a command that is still waiting.
    state.job_control.reset();
    let outcome = controller.send_command(&line, &state.job_control);
    if changes_machine_coordinates(&line) {
        // Homing, or a setting that moves zero or changes the position report: a remembered
        // machine position may no longer be valid.
        state.clear_user_origin();
    }
    outcome.map_err(|e| e.to_string())
}

/// Emergency stop: the job loop is told to stop sending *first*, then GRBL is soft-reset
/// (which halts motion and switches the laser off). Works even when no job is running.
#[tauri::command(async)]
pub fn machine_stop(state: State<'_, AppState>) -> Result<(), String> {
    stop_machine(&state)
}

pub(crate) fn stop_machine(state: &AppState) -> Result<(), String> {
    state.job_control.request_abort();
    state.clear_user_origin();
    realtime(state)?.stop().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use makerlaser_common::Point2;

    #[test]
    fn job_events_serialise_with_a_type_tag_the_ui_can_switch_on() {
        let json = serde_json::to_string(&JobEventPayload::Progress { done: 3, total: 9 }).unwrap();
        assert_eq!(json, r#"{"type":"progress","done":3,"total":9}"#);
        let json = serde_json::to_string(&JobEventPayload::Completed).unwrap();
        assert_eq!(json, r#"{"type":"completed"}"#);
    }

    fn project_with_a_square(start_from: &str) -> ProjectFile {
        use makerlaser_common::{LayerKind, Path2D, WorkspaceObject};
        let mut p = crate::state::default_project();
        let layer = p
            .layers
            .iter()
            .find(|l| l.kind == LayerKind::Cut)
            .unwrap()
            .id;
        let square = Path2D::new(
            vec![
                Point2::new(10.0, 20.0),
                Point2::new(40.0, 20.0),
                Point2::new(40.0, 60.0),
                Point2::new(10.0, 60.0),
            ],
            true,
        );
        let mut o = WorkspaceObject::new_vector("sq", vec![square], 0);
        o.layer_id = Some(layer);
        p.objects.push(o);
        let settings = format!(
            r#"{{"units":"mm","grid_spacing_mm":10.0,"show_grid":true,"show_origin":true,"start_from":"{start_from}","job_origin":"center"}}"#
        );
        p.settings = serde_json::from_str(&settings).unwrap();
        p
    }

    fn square_object(name: &str, x: f64, y: f64) -> makerlaser_common::WorkspaceObject {
        use makerlaser_common::{Path2D, WorkspaceObject};
        let square = Path2D::new(
            vec![
                Point2::new(x, y),
                Point2::new(x + 10.0, y),
                Point2::new(x + 10.0, y + 10.0),
                Point2::new(x, y + 10.0),
            ],
            true,
        );
        WorkspaceObject::new_vector(name, vec![square], 1)
    }

    fn frame_box(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> BoundingBox {
        BoundingBox {
            min: Point2::new(min_x, min_y),
            max: Point2::new(max_x, max_y),
        }
    }

    #[test]
    fn machine_frame_ignores_hidden_objects() {
        let mut project = project_with_a_square("absolute");
        let mut hidden = square_object("hidden", 100.0, 100.0);
        hidden.visible = false;
        project.objects.push(hidden);

        assert_eq!(
            frame_extent(&project),
            Some(frame_box(10.0, 20.0, 40.0, 60.0))
        );
    }

    #[test]
    fn machine_frame_ignores_objects_on_disabled_layers() {
        let mut project = project_with_a_square("absolute");
        let disabled_layer = project
            .layers
            .iter_mut()
            .find(|layer| layer.kind == makerlaser_common::LayerKind::Fill)
            .unwrap();
        disabled_layer.enabled = false;
        let layer_id = disabled_layer.id;
        let mut disabled = square_object("disabled", 100.0, 100.0);
        disabled.layer_id = Some(layer_id);
        project.objects.push(disabled);

        assert_eq!(
            frame_extent(&project),
            Some(frame_box(10.0, 20.0, 40.0, 60.0))
        );
    }

    #[test]
    fn machine_frame_ignores_unassigned_objects() {
        let mut project = project_with_a_square("absolute");
        project
            .objects
            .push(square_object("unassigned", 100.0, 100.0));

        assert_eq!(
            frame_extent(&project),
            Some(frame_box(10.0, 20.0, 40.0, 60.0))
        );
    }

    #[test]
    fn machine_frame_frames_transformed_objects_in_world_coordinates() {
        let mut project = project_with_a_square("absolute");
        project.objects[0].transform = makerlaser_common::Transform2D::translate(5.0, -10.0);

        assert_eq!(
            frame_extent(&project),
            Some(frame_box(15.0, 10.0, 45.0, 50.0))
        );
    }

    #[test]
    fn absolute_start_from_has_no_placement() {
        let state = AppState::default();
        let project = crate::state::default_project();
        assert!(relative_placement(&state, &project).unwrap().is_none());
    }

    #[test]
    fn current_position_anchors_the_job_origin_in_machine_coordinates() {
        let state = AppState::default();
        let project = project_with_a_square("current_position");
        // The artwork spans X 10..40, Y 20..60 on screen; its centre is (25, 40), which is
        // (25, 260) on a 300 mm bed with the origin at the bottom left.
        let p = relative_placement(&state, &project).unwrap().unwrap();
        assert_eq!(
            p,
            Placement {
                anchor: (25.0, 260.0),
                user_origin: None
            }
        );
    }

    #[test]
    fn user_origin_start_needs_a_stored_user_origin() {
        let state = AppState::default();
        let project = project_with_a_square("user_origin");
        let err = relative_placement(&state, &project).unwrap_err();
        assert!(err.contains("no user origin is set"), "{err}");
        *state.user_origin.lock().unwrap() = Some((120.0, 80.0));
        let p = relative_placement(&state, &project).unwrap().unwrap();
        assert_eq!(p.user_origin, Some((120.0, 80.0)));
    }

    #[test]
    fn a_relative_start_with_nothing_to_place_is_refused() {
        let state = AppState::default();
        let mut project = project_with_a_square("current_position");
        project.objects.clear();
        let err = relative_placement(&state, &project).unwrap_err();
        assert!(err.contains("Nothing to place"), "{err}");
    }

    #[test]
    fn running_guard_clears_the_flag_on_drop() {
        let flag = Arc::new(AtomicBool::new(true));
        {
            let _g = RunningGuard(flag.clone());
        }
        assert!(!flag.load(Ordering::SeqCst));
    }

    /// A controller that records what Unlock does to it and reports a fixed state.
    struct UnlockTestController {
        state: MachineState,
        unlock_calls: Arc<std::sync::atomic::AtomicUsize>,
        program_calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl makerlaser_machine::Controller for UnlockTestController {
        fn connect(&mut self, _port_name: &str, _baud_rate: u32) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn disconnect(&mut self) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn is_connected(&self) -> bool {
            true
        }

        fn query_status(&mut self) -> makerlaser_machine::Result<GrblStatus> {
            Ok(GrblStatus {
                state: self.state,
                position: makerlaser_machine::Position3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                is_machine_position: true,
                feed_rate_mm_min: 0.0,
                spindle_value: 0.0,
            })
        }

        fn jog(
            &mut self,
            _dx_mm: f64,
            _dy_mm: f64,
            _feed_mm_min: f64,
        ) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn home(&mut self) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn unlock(&mut self) -> makerlaser_machine::Result<()> {
            self.unlock_calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn set_origin(&mut self) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn frame(
            &mut self,
            _min: (f64, f64),
            _max: (f64, f64),
            _feed_mm_min: f64,
        ) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn run_program(
            &mut self,
            _lines: &[String],
            _control: &makerlaser_machine::JobControl,
            _on_event: &mut dyn FnMut(JobEvent<'_>),
        ) -> makerlaser_machine::Result<()> {
            self.program_calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn realtime_handle(&self) -> Option<Arc<dyn makerlaser_machine::RealtimeControl>> {
            None
        }
    }

    fn state_with_controller(
        machine_state: MachineState,
    ) -> (
        AppState,
        Arc<std::sync::atomic::AtomicUsize>,
        Arc<std::sync::atomic::AtomicUsize>,
    ) {
        let state = AppState::default();
        let unlock_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let program_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        *state.controller.lock().unwrap() = Box::new(UnlockTestController {
            state: machine_state,
            unlock_calls: unlock_calls.clone(),
            program_calls: program_calls.clone(),
        });
        (state, unlock_calls, program_calls)
    }

    #[test]
    fn unlock_reports_the_controller_state_and_never_starts_a_program() {
        let (state, unlock_calls, program_calls) = state_with_controller(MachineState::Idle);

        let report = unlock_machine(&state).unwrap();

        assert_eq!(report.state, Some(MachineState::Idle));
        assert_ne!(report.state, Some(MachineState::Alarm));
        assert_eq!(unlock_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            program_calls.load(Ordering::SeqCst),
            0,
            "unlock must never run a program"
        );
    }

    #[test]
    fn a_controller_that_stays_in_alarm_is_not_reported_as_unlocked() {
        let (state, _, _) = state_with_controller(MachineState::Alarm);

        let report = unlock_machine(&state).unwrap();

        assert_eq!(report.state, Some(MachineState::Alarm));
    }

    #[test]
    fn unlock_needs_a_connected_machine() {
        let state = AppState::default();
        let err = unlock_machine(&state).unwrap_err();
        assert!(err.contains("No machine"), "{err}");
    }

    #[test]
    fn unlock_is_refused_while_a_job_is_running() {
        let (state, unlock_calls, _) = state_with_controller(MachineState::Alarm);
        state.job_running.store(true, Ordering::SeqCst);

        let err = unlock_machine(&state).unwrap_err();

        assert!(err.contains("job is running"), "{err}");
        assert_eq!(unlock_calls.load(Ordering::SeqCst), 0);
    }

    fn prepared_state() -> AppState {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::CurrentPosition);
        crate::prepared::prepare_current_job(&state).unwrap();
        state
    }

    /// Records which completion path Frame uses and exactly what it streams.
    struct FrameTestController {
        direct_frames: Arc<std::sync::atomic::AtomicUsize>,
        programs: Arc<std::sync::Mutex<Vec<Vec<String>>>>,
        fail_program: bool,
    }

    impl makerlaser_machine::Controller for FrameTestController {
        fn connect(&mut self, _port_name: &str, _baud_rate: u32) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn disconnect(&mut self) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn is_connected(&self) -> bool {
            true
        }

        fn query_status(&mut self) -> makerlaser_machine::Result<GrblStatus> {
            Ok(GrblStatus {
                state: MachineState::Idle,
                position: makerlaser_machine::Position3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                is_machine_position: true,
                feed_rate_mm_min: 0.0,
                spindle_value: 0.0,
            })
        }

        fn jog(
            &mut self,
            _dx_mm: f64,
            _dy_mm: f64,
            _feed_mm_min: f64,
        ) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn home(&mut self) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn unlock(&mut self) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn set_origin(&mut self) -> makerlaser_machine::Result<()> {
            Ok(())
        }

        fn frame(
            &mut self,
            _min: (f64, f64),
            _max: (f64, f64),
            _feed_mm_min: f64,
        ) -> makerlaser_machine::Result<()> {
            self.direct_frames.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn run_program(
            &mut self,
            lines: &[String],
            _control: &makerlaser_machine::JobControl,
            _on_event: &mut dyn FnMut(JobEvent<'_>),
        ) -> makerlaser_machine::Result<()> {
            self.programs.lock().unwrap().push(lines.to_vec());
            if self.fail_program {
                return Err(MachineError::AlarmActive("test alarm".into()));
            }
            Ok(())
        }

        fn realtime_handle(&self) -> Option<Arc<dyn makerlaser_machine::RealtimeControl>> {
            None
        }
    }

    fn state_with_frame_controller(
        fail_program: bool,
    ) -> (
        AppState,
        Arc<std::sync::atomic::AtomicUsize>,
        Arc<std::sync::Mutex<Vec<Vec<String>>>>,
    ) {
        let state = AppState::default();
        let direct_frames = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let programs = Arc::new(std::sync::Mutex::new(Vec::new()));
        *state.controller.lock().unwrap() = Box::new(FrameTestController {
            direct_frames: direct_frames.clone(),
            programs: programs.clone(),
            fail_program,
        });
        (state, direct_frames, programs)
    }

    fn last_laser_command(program: &[String]) -> Option<&str> {
        program
            .iter()
            .rev()
            .map(|line| line.trim_start())
            .find(|line| line.starts_with("M3") || line.starts_with("M4") || line.starts_with("M5"))
    }

    #[test]
    fn normal_laser_off_frame_uses_the_completing_program_path() {
        let (state, direct_frames, programs) = state_with_frame_controller(false);

        run_frame(&state, (10.0, 20.0), (40.0, 60.0), 3000.0, None, None).unwrap();

        assert_eq!(
            direct_frames.load(Ordering::SeqCst),
            0,
            "the direct frame path never waits for the controller to return to Idle"
        );
        assert!(
            !state.job_running.load(Ordering::SeqCst),
            "Frame is not Start"
        );
        let programs = programs.lock().unwrap();
        assert_eq!(programs.len(), 1);
        let program = &programs[0];
        assert!(
            !program.iter().any(|line| {
                let line = line.trim_start();
                line.starts_with("M3") || line.starts_with("M4")
            }),
            "a laser-off frame must never enable the laser: {program:?}"
        );
        assert_eq!(last_laser_command(program), Some("M5"), "{program:?}");
    }

    #[test]
    fn laser_on_frame_uses_the_same_path_with_the_limited_power() {
        let (state, direct_frames, programs) = state_with_frame_controller(false);

        run_frame(&state, (10.0, 20.0), (40.0, 60.0), 3000.0, None, Some(10)).unwrap();

        assert_eq!(direct_frames.load(Ordering::SeqCst), 0);
        let programs = programs.lock().unwrap();
        let program = &programs[0];
        assert!(program.iter().any(|line| line == "M4 S10"), "{program:?}");
        assert_eq!(last_laser_command(program), Some("M5"), "{program:?}");
    }

    #[test]
    fn a_failed_frame_is_an_error_and_forgets_the_user_origin() {
        let (state, _, _) = state_with_frame_controller(true);
        *state.user_origin.lock().unwrap() = Some((10.0, 20.0));

        let err = run_frame(&state, (10.0, 20.0), (40.0, 60.0), 3000.0, None, None).unwrap_err();

        assert!(err.contains("test alarm"), "{err}");
        assert!(state.user_origin.lock().unwrap().is_none());
    }

    #[test]
    fn frame_clears_a_previous_abort_before_streaming() {
        let (state, _, _) = state_with_frame_controller(false);
        state.job_control.request_abort();

        run_frame(&state, (10.0, 20.0), (40.0, 60.0), 3000.0, None, None).unwrap();

        assert!(!state.job_control.is_aborted());
    }

    fn assert_still_prepared(state: &AppState) {
        assert!(state.prepared.lock().unwrap().is_some());
    }

    #[test]
    fn disconnect_does_not_invalidate_a_prepared_job() {
        let state = prepared_state();
        disconnect_machine(&state).unwrap();
        assert_still_prepared(&state);
    }

    #[test]
    fn reconnect_does_not_invalidate_a_prepared_job() {
        let state = prepared_state();
        connect_machine(&state, String::new(), 115_200, true).unwrap();
        disconnect_machine(&state).unwrap();
        connect_machine(&state, String::new(), 115_200, true).unwrap();
        assert_still_prepared(&state);
    }

    #[test]
    fn stop_does_not_invalidate_a_prepared_job() {
        let state = prepared_state();
        connect_machine(&state, String::new(), 115_200, true).unwrap();
        stop_machine(&state).unwrap();
        assert_still_prepared(&state);
    }
}

#[cfg(test)]
mod send_api_tests {
    use super::*;

    fn prepared_state() -> AppState {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::CurrentPosition);
        crate::prepared::prepare_current_job(&state).unwrap();
        state
    }

    fn send_token(state: &AppState) -> String {
        state
            .send_session
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .token
            .clone()
    }

    fn prepared_job(state: &AppState) -> PreparedJob {
        state.prepared.lock().unwrap().as_ref().unwrap().clone()
    }

    #[test]
    fn only_one_job_can_begin_at_a_time() {
        let state = AppState::default();
        let first = begin_running(&state).unwrap();
        assert!(begin_running(&state).is_err());
        drop(first);
        assert!(begin_running(&state).is_ok());
    }

    #[test]
    fn jog_validation_refuses_non_finite_and_oversized_moves() {
        for (dx, dy, feed) in [
            (f64::NAN, 0.0, 1000.0),
            (0.0, f64::INFINITY, 1000.0),
            (0.0, 0.0, f64::NAN),
            (0.0, 0.0, 0.0),
            (1001.0, 0.0, 1000.0),
            (0.0, -1001.0, 1000.0),
        ] {
            assert!(
                validate_jog_values(dx, dy, feed).is_err(),
                "{dx} {dy} {feed}"
            );
        }
        assert!(validate_jog_values(1000.0, -1000.0, 1.0).is_ok());
    }

    #[test]
    fn prepared_start_plan_uses_the_snapshot_not_later_generated_lines() {
        let state = prepared_state();
        let prepared = prepared_job(&state);
        state.generated.lock().unwrap().as_mut().unwrap().lines = vec!["M5".to_string()];

        let (lines, relative) = prepared_start_plan(&state, &prepared).unwrap();
        assert_eq!(lines, prepared.lines());
        assert!(relative.is_some());
    }

    #[test]
    fn prepared_frame_plan_uses_the_snapshot_not_later_project_edits() {
        let state = prepared_state();
        let prepared = prepared_job(&state);
        let expected = frame_rectangle(prepared.machine(), prepared.extent());
        let first = prepared_frame_plan(&state, &prepared).unwrap();
        assert_eq!((first.min, first.max), expected);

        state.project.lock().unwrap().objects[0].transform =
            makerlaser_common::Transform2D::translate(100.0, 100.0);
        let second = prepared_frame_plan(&state, &prepared).unwrap();
        assert_eq!((second.min, second.max), expected);
    }

    #[test]
    fn prepared_frame_plan_needs_the_user_origin_at_execution_time() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::UserOrigin);
        crate::prepared::prepare_current_job(&state).unwrap();
        let prepared = prepared_job(&state);
        let err = prepared_frame_plan(&state, &prepared).unwrap_err();
        assert!(err.contains("no user origin is set"), "{err}");

        *state.user_origin.lock().unwrap() = Some((120.0, 80.0));
        let plan = prepared_frame_plan(&state, &prepared).unwrap();
        assert!(plan.relative.is_some());
    }

    #[test]
    fn stop_disconnect_and_reconnect_keep_the_send_token() {
        let state = prepared_state();
        let first = send_token(&state);

        connect_machine(&state, String::new(), 115_200, true).unwrap();
        stop_machine(&state).unwrap();
        assert_eq!(send_token(&state), first);

        disconnect_machine(&state).unwrap();
        assert_eq!(send_token(&state), first);

        connect_machine(&state, String::new(), 115_200, true).unwrap();
        assert_eq!(send_token(&state), first);
    }

    #[test]
    fn unlock_keeps_the_prepared_job_and_the_send_token() {
        let state = prepared_state();
        let token = send_token(&state);
        connect_machine(&state, String::new(), 115_200, true).unwrap();

        let report = unlock_machine(&state).unwrap();

        assert_eq!(report.state, Some(MachineState::Idle));
        assert!(state.prepared.lock().unwrap().is_some());
        assert_eq!(send_token(&state), token);
        assert!(
            !is_running(&state),
            "unlock must not start the prepared job"
        );
    }

    #[test]
    fn a_prepared_job_can_start_without_a_tauri_handle() {
        let state = prepared_state();
        connect_machine(&state, String::new(), 115_200, true).unwrap();
        let prepared = prepared_job(&state);

        run_prepared_job(&state, &prepared, None).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while is_running(&state) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!is_running(&state));
        assert!(state.prepared.lock().unwrap().is_some());
    }
}
