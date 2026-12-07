//! Prepared jobs for a future authenticated Send to Laser remote.
//!
//! Preparation snapshots the current, already validated Rust-side job. It deliberately does not
//! place the G-code physically: Current position and User origin are resolved when Frame or
//! Start is invoked.

use std::time::{SystemTime, UNIX_EPOCH};

use makerlaser_common::project::{JobOrigin, StartFrom};
use makerlaser_common::{BoundingBox, MachineProfile, ProjectFile};
use makerlaser_project::{SafetyReport, BOUNDS_TOLERANCE_MM};
use serde::Serialize;
use tauri::State;
use uuid::Uuid;

use crate::commands::machine_cmds::frame_rectangle;
use crate::placement::{checked_frame_laser_percent, FRAME_LASER_DEFAULT_PERCENT};
use crate::state::{fingerprint, lock, new_send_token, AppState, GeneratedJob, SendSession};

/// An immutable snapshot of one validated generated job and the project that produced it.
///
/// The G-code is deliberately kept before physical placement. `lines` are the program the
/// preview showed; `place_program` is run only when Frame or Start is invoked, so Current
/// position is evaluated after the head has been jogged.
#[derive(Debug, Clone)]
pub struct PreparedJob {
    id: Uuid,
    created_at_unix_ms: u64,
    name: String,
    lines: Vec<String>,
    /// Kept for the Phase 2 execution endpoint; preparation has already proved it safe.
    safety: SafetyReport,
    /// Kept for Phase 2 execution/revalidation.
    #[allow(dead_code)]
    fingerprint: u64,
    /// Visible artwork extent in workspace coordinates.
    extent: BoundingBox,
    /// Machine profile snapshot used to turn `extent` into frame coordinates and placement.
    machine: MachineProfile,
    start_from: StartFrom,
    job_origin: JobOrigin,
}

/// The small job description returned to the desktop for a future Send to Laser dialog.
#[derive(Debug, Clone, Serialize)]
pub struct PreparedJobManifest {
    pub id: Uuid,
    pub name: String,
    pub line_count: usize,
    pub width_mm: f64,
    pub height_mm: f64,
    /// Visible artwork extent in workspace coordinates.
    pub bounds: BoundingBox,
    pub start_from: StartFrom,
    pub job_origin: JobOrigin,
    pub created_at_unix_ms: u64,
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl PreparedJob {
    /// Builds the snapshot from exactly one generated job and the project it was generated from.
    /// Every field is copied from that pair, so generated lines/safety cannot be mixed with
    /// another project's machine, extent or placement settings.
    fn from_consistent_generation(
        job: &GeneratedJob,
        project: &ProjectFile,
    ) -> Result<Self, String> {
        if !job.safety.is_safe_to_run() {
            return Err(format!(
                "Safety check failed: {}",
                job.safety.errors.join(" ")
            ));
        }
        let project_fingerprint = fingerprint(project);
        if job.fingerprint != project_fingerprint {
            return Err(
                "The project changed after the G-code was generated. Generate and preview again."
                    .to_string(),
            );
        }
        let extent = project.job_extent().ok_or_else(|| {
            "Nothing to prepare: no visible artwork is assigned to an enabled layer.".to_string()
        })?;
        if ![extent.min.x, extent.min.y, extent.max.x, extent.max.y]
            .iter()
            .all(|value| value.is_finite())
        {
            return Err("The job bounds are not valid positions.".to_string());
        }
        if !project.settings.job_origin.anchor(&extent).is_finite() {
            return Err("The job origin is not a valid position.".to_string());
        }

        Ok(PreparedJob {
            id: Uuid::new_v4(),
            created_at_unix_ms: now_unix_ms(),
            name: project.name.clone(),
            lines: job.lines.clone(),
            safety: job.safety.clone(),
            fingerprint: project_fingerprint,
            extent,
            machine: project.machine.clone(),
            start_from: project.settings.start_from,
            job_origin: project.settings.job_origin,
        })
    }

    pub(crate) fn manifest(&self) -> PreparedJobManifest {
        PreparedJobManifest {
            id: self.id,
            name: self.name.clone(),
            line_count: self.lines.len(),
            width_mm: self.extent.width(),
            height_mm: self.extent.height(),
            bounds: self.extent,
            start_from: self.start_from,
            job_origin: self.job_origin,
            created_at_unix_ms: self.created_at_unix_ms,
        }
    }

    pub(crate) fn id(&self) -> Uuid {
        self.id
    }

    pub(crate) fn lines(&self) -> &[String] {
        &self.lines
    }

    pub(crate) fn safety(&self) -> &SafetyReport {
        &self.safety
    }

    pub(crate) fn extent(&self) -> &BoundingBox {
        &self.extent
    }

    pub(crate) fn machine(&self) -> &MachineProfile {
        &self.machine
    }

    pub(crate) fn start_from(&self) -> StartFrom {
        self.start_from
    }

    pub(crate) fn job_origin(&self) -> JobOrigin {
        self.job_origin
    }
}

/// Snapshots the current generated job, after checking it still matches the Rust project.
/// The returned manifest contains no G-code. Convenience for tests and callers that do not
/// frame; the desktop command passes the remembered framing power instead.
#[cfg(test)]
pub(crate) fn prepare_current_job(state: &AppState) -> Result<PreparedJobManifest, String> {
    prepare_current_job_with_frame_power(state, None)
}

/// Snapshots the current generated job and records the desktop's remembered framing power in
/// the new Send session. `None` uses the safe default. The power is checked against the same
/// limits as a laser-on frame before any state changes.
pub(crate) fn prepare_current_job_with_frame_power(
    state: &AppState,
    frame_laser_percent: Option<f64>,
) -> Result<PreparedJobManifest, String> {
    let frame_laser_percent = match frame_laser_percent {
        Some(percent) => checked_frame_laser_percent(percent)?,
        None => FRAME_LASER_DEFAULT_PERCENT,
    };
    // Keep `generated` and `project` locked until the snapshot is installed. Otherwise a
    // concurrent generate/open could replace the job (and clear `prepared`) after this function
    // read the old pair but before it publishes the snapshot, leaving the phone able to start
    // job output the desktop has already replaced.
    let generated = lock(&state.generated)?;
    let job = generated
        .as_ref()
        .ok_or_else(|| "Generate the toolpath first.".to_string())?;
    let project = lock(&state.project)?;
    let prepared = PreparedJob::from_consistent_generation(job, &project)?;

    if !prepared
        .extent
        .fits_within(&prepared.machine.bed_bounds(), BOUNDS_TOLERANCE_MM)
    {
        return Err(
            "The artwork reaches outside the machine bed; move it inside before preparing the job."
                .to_string(),
        );
    }
    let (min, max) = frame_rectangle(&prepared.machine, &prepared.extent);
    if ![min.0, min.1, max.0, max.1]
        .iter()
        .all(|value| value.is_finite())
    {
        return Err("The job bounds are not valid positions.".to_string());
    }

    let manifest = prepared.manifest();
    let prepared_id = prepared.id;
    let session = SendSession {
        token: new_send_token(),
        prepared_id,
        frame_laser_percent,
    };
    // Hold both locks before changing either, so requests cannot see a new job with the old
    // session or a new token with the old job.
    let mut prepared_slot = lock(&state.prepared)?;
    let mut session_slot = lock(&state.send_session)?;
    *prepared_slot = Some(prepared);
    *session_slot = Some(session);
    Ok(manifest)
}

/// Snapshots the job and records the desktop's current framing power for the phone remote.
/// `frame_laser_percent` is optional so an older caller still works; it is never sent to the
/// phone as a command, only used by the backend when the phone asks for laser-on framing.
#[tauri::command(async)]
pub fn prepare_job(
    state: State<'_, AppState>,
    frame_laser_percent: Option<f64>,
) -> Result<PreparedJobManifest, String> {
    prepare_current_job_with_frame_power(&state, frame_laser_percent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::machine_cmds::relative_placement_for;
    use makerlaser_project::SafetyReport;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[test]
    fn preparing_without_generated_output_is_rejected() {
        let state = AppState::default();
        let err = prepare_current_job(&state).unwrap_err();
        assert!(err.contains("Generate the toolpath first"), "{err}");
    }

    #[test]
    fn unsafe_generated_output_is_rejected() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::Absolute);
        state
            .generated
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .safety
            .errors
            .push("laser power is too high".to_string());

        let err = prepare_current_job(&state).unwrap_err();
        assert!(err.contains("Safety check failed"), "{err}");
        assert!(state.prepared.lock().unwrap().is_none());
    }

    #[test]
    fn a_fingerprint_mismatch_is_rejected() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::Absolute);
        state.project.lock().unwrap().name = "changed after generation".to_string();

        let err = prepare_current_job(&state).unwrap_err();
        assert!(err.contains("project changed"), "{err}");
    }

    #[test]
    fn user_origin_preparation_succeeds_before_an_origin_is_set() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::UserOrigin);
        assert!(state.user_origin.lock().unwrap().is_none());

        let manifest = prepare_current_job(&state).unwrap();

        assert_eq!(manifest.start_from, StartFrom::UserOrigin);
        assert!(state.user_origin.lock().unwrap().is_none());
    }

    #[test]
    fn runtime_placement_still_requires_a_user_origin() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::UserOrigin);
        prepare_current_job(&state).unwrap();

        let prepared = state.prepared.lock().unwrap();
        let prepared = prepared.as_ref().unwrap();
        let err = relative_placement_for(
            &state,
            prepared.start_from,
            prepared.job_origin,
            &prepared.extent,
            &prepared.machine,
        )
        .unwrap_err();
        assert!(err.contains("no user origin is set"), "{err}");
    }

    #[test]
    fn artwork_outside_the_bed_is_rejected() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::Absolute);
        let moved_fingerprint = {
            let mut project = state.project.lock().unwrap();
            project.objects.last_mut().unwrap().transform =
                makerlaser_common::Transform2D::translate(1_000.0, 0.0);
            fingerprint(&project)
        };
        state
            .generated
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .fingerprint = moved_fingerprint;

        let err = prepare_current_job(&state).unwrap_err();
        assert!(err.contains("outside the machine bed"), "{err}");
        assert!(state.prepared.lock().unwrap().is_none());
    }

    #[test]
    fn non_finite_bounds_are_rejected() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::Absolute);
        let non_finite_fingerprint = {
            let mut project = state.project.lock().unwrap();
            project.objects.last_mut().unwrap().transform = makerlaser_common::Transform2D {
                a: f64::NAN,
                d: f64::NAN,
                ..makerlaser_common::Transform2D::IDENTITY
            };
            fingerprint(&project)
        };
        state
            .generated
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .fingerprint = non_finite_fingerprint;

        let err = prepare_current_job(&state).unwrap_err();
        assert!(err.contains("not valid positions"), "{err}");
        assert!(state.prepared.lock().unwrap().is_none());
    }

    #[test]
    fn successful_preparation_copies_the_full_rust_side_job() {
        let state = AppState::default();
        let project = crate::state::install_test_job(&state, StartFrom::Absolute);
        let raw = state
            .generated
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .lines
            .clone();

        let manifest = prepare_current_job(&state).unwrap();
        let prepared = state.prepared.lock().unwrap();
        let prepared = prepared.as_ref().unwrap();

        assert_eq!(prepared.lines, raw);
        assert_eq!(prepared.safety, SafetyReport::default());
        assert_eq!(prepared.fingerprint, fingerprint(&project));
        assert_eq!(prepared.name, project.name);
        assert_eq!(prepared.extent, project.job_extent().unwrap());
        assert_eq!(prepared.machine, project.machine);
        assert_eq!(prepared.start_from, StartFrom::Absolute);
        assert_eq!(prepared.job_origin, JobOrigin::Center);
        assert_eq!(manifest.id, prepared.id);
        assert_eq!(manifest.line_count, raw.len());
        assert_eq!(manifest.width_mm, prepared.extent.width());
        assert_eq!(manifest.height_mm, prepared.extent.height());
    }

    #[test]
    fn preparation_keeps_the_generated_job_locked_until_the_snapshot_is_published() {
        let state = Arc::new(AppState::default());
        crate::state::install_test_job(&state, StartFrom::Absolute);

        // Hold the publish slot so preparation stops just before installing its snapshot.
        let prepared_slot = state.prepared.lock().unwrap();
        let worker_state = Arc::clone(&state);
        let worker = std::thread::spawn(move || prepare_current_job(&worker_state));

        // While preparation waits to publish, it must still hold `generated`, so a concurrent
        // generate/new/open cannot replace the job and then have the old snapshot installed
        // after its clear.
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut holds_generated = false;
        while Instant::now() < deadline {
            if state.generated.try_lock().is_err() {
                holds_generated = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            holds_generated,
            "preparation released the generated job before publishing the snapshot"
        );

        drop(prepared_slot);
        worker.join().unwrap().unwrap();
        assert!(state.prepared.lock().unwrap().is_some());
    }

    #[test]
    fn preparing_again_replaces_the_previous_snapshot() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::Absolute);

        let first = prepare_current_job(&state).unwrap();
        let second = prepare_current_job(&state).unwrap();

        assert_ne!(first.id, second.id);
        let prepared = state.prepared.lock().unwrap();
        assert_eq!(prepared.as_ref().unwrap().id, second.id);
    }

    #[test]
    fn the_desktop_framing_power_is_carried_into_the_send_session() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::Absolute);

        prepare_current_job_with_frame_power(&state, Some(3.5)).unwrap();

        let session = state.send_session.lock().unwrap();
        assert_eq!(session.as_ref().unwrap().frame_laser_percent, 3.5);
    }

    #[test]
    fn preparation_without_a_framing_power_uses_the_safe_default() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::Absolute);

        prepare_current_job(&state).unwrap();

        let session = state.send_session.lock().unwrap();
        assert_eq!(
            session.as_ref().unwrap().frame_laser_percent,
            crate::placement::FRAME_LASER_DEFAULT_PERCENT
        );
    }

    #[test]
    fn an_out_of_range_framing_power_is_refused_before_anything_is_prepared() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::Absolute);

        let err = prepare_current_job_with_frame_power(&state, Some(50.0)).unwrap_err();

        assert!(err.contains("framing laser power"), "{err}");
        assert!(state.prepared.lock().unwrap().is_none());
        assert!(state.send_session.lock().unwrap().is_none());
    }

    #[test]
    fn current_position_preparation_needs_no_controller_and_placement_is_deferred() {
        let state = AppState::default();
        crate::state::install_test_job(&state, StartFrom::CurrentPosition);
        let raw = state
            .generated
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .lines
            .clone();
        assert!(!state.controller.lock().unwrap().is_connected());
        let held_controller = state.controller.lock().unwrap();
        assert!(state.controller().is_err());
        prepare_current_job(&state).unwrap();
        drop(held_controller);

        let prepared = state.prepared.lock().unwrap();
        let prepared = prepared.as_ref().unwrap();
        assert_eq!(prepared.lines, raw);
        assert!(
            !prepared.lines.iter().any(|line| line.starts_with("G92 X")),
            "preparation must not freeze the physical placement"
        );

        let placement = relative_placement_for(
            &state,
            prepared.start_from,
            prepared.job_origin,
            &prepared.extent,
            &prepared.machine,
        )
        .unwrap()
        .unwrap();
        let run_lines = crate::placement::place_program(&prepared.lines, Some(&placement)).unwrap();
        assert!(
            run_lines.iter().any(|line| line.starts_with("G92 X")),
            "placement should be added only when the job is run"
        );
    }
}
