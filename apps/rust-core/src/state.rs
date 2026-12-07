//! Application state. The React store is the source of truth while editing; it pushes the
//! whole project here (`sync_project`) before anything that needs the Rust side (generate,
//! save, frame, start). Image bytes live only here, keyed by asset id.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

#[cfg(test)]
use makerlaser_common::project::{JobOrigin, StartFrom};
use makerlaser_common::{MachineProfile, ProjectFile};
use makerlaser_machine::{Controller, JobControl, RealtimeControl, Simulator};
use makerlaser_project::SafetyReport;
use uuid::Uuid;

use crate::prepared::PreparedJob;

pub const POISONED: &str =
    "An internal lock was poisoned by an earlier error. Please save your work and restart MakerLaser.";

/// The most recently generated job: exactly what `machine_start` will run.
pub struct GeneratedJob {
    pub lines: Vec<String>,
    pub safety: SafetyReport,
    /// Fingerprint of the project the job was generated from.
    pub fingerprint: u64,
}

/// The access token for the local Send to Laser API and the prepared job it belongs to.
///
/// The token outlives `prepared` so Stop, Status and Unlock still work after a project change.
/// It is rotated only when preparation succeeds, and the id prevents an old request that raced
/// a replacement from controlling the new job.
///
/// `frame_laser_percent` is the desktop's remembered framing power at pairing time. The phone
/// may ask for laser-on framing but never chooses the power: the backend applies this value
/// through the same [`crate::placement::frame_laser_s`] limit as the desktop.
#[derive(Debug, Clone)]
pub struct SendSession {
    pub token: String,
    pub prepared_id: Uuid,
    pub frame_laser_percent: f64,
}

struct ActiveDiscovery {
    id: u64,
    cancel: Arc<AtomicBool>,
}

/// The cancellation handle for one network scan. The command keeps its id so a late cancel
/// cannot affect a later scan.
#[derive(Debug)]
pub struct DiscoveryScan {
    pub id: u64,
    pub cancel: Arc<AtomicBool>,
}

static NEXT_DISCOVERY_ID: AtomicU64 = AtomicU64::new(1);

pub struct AppState {
    pub project: Mutex<ProjectFile>,
    pub assets: Mutex<HashMap<Uuid, Vec<u8>>>,
    pub controller: Arc<Mutex<Box<dyn Controller>>>,
    pub realtime: Mutex<Option<Arc<dyn RealtimeControl>>>,
    pub job_control: JobControl,
    pub job_running: Arc<AtomicBool>,
    pub generated: Mutex<Option<GeneratedJob>>,
    pub prepared: Mutex<Option<PreparedJob>>,
    pub send_session: Mutex<Option<SendSession>>,
    pub project_path: Mutex<Option<PathBuf>>,
    /// The one explicitly started network scan, if any. Never a recurring background scan.
    discovery: Mutex<Option<ActiveDiscovery>>,
    /// Machine position (`MPos`) of the User origin for Start From. Only valid until the
    /// controller is reset or reconnected, so it is never saved with the project.
    pub user_origin: Arc<Mutex<Option<(f64, f64)>>>,
}

impl Default for AppState {
    fn default() -> Self {
        AppState {
            project: Mutex::new(default_project()),
            assets: Mutex::new(HashMap::new()),
            // Not connected until the user connects; this just provides a valid object.
            controller: Arc::new(Mutex::new(Box::new(Simulator::new()) as Box<dyn Controller>)),
            realtime: Mutex::new(None),
            job_control: JobControl::new(),
            job_running: Arc::new(AtomicBool::new(false)),
            generated: Mutex::new(None),
            prepared: Mutex::new(None),
            send_session: Mutex::new(None),
            project_path: Mutex::new(None),
            discovery: Mutex::new(None),
            user_origin: Arc::new(Mutex::new(None)),
        }
    }
}

pub fn default_project() -> ProjectFile {
    ProjectFile::new("Untitled", MachineProfile::tts55_pro())
}

/// Locks a mutex, turning poisoning into a user-visible error instead of a panic.
pub fn lock<T>(m: &Mutex<T>) -> Result<MutexGuard<'_, T>, String> {
    m.lock().map_err(|_| POISONED.to_string())
}

impl AppState {
    /// Forgets the User origin. It is a machine position, so it is only valid until the
    /// controller is reset: connecting, disconnecting, stopping and a failed job all clear it.
    pub fn clear_user_origin(&self) {
        if let Ok(mut origin) = self.user_origin.lock() {
            *origin = None;
        }
    }

    /// Forgets the prepared remote snapshot. New/open projects and a replacement generated
    /// job invalidate it; connection changes, Stop, Frame and job execution do not. The Send
    /// to Laser token is deliberately kept so Stop and Status still work.
    pub fn clear_prepared(&self) {
        if let Ok(mut prepared) = self.prepared.lock() {
            *prepared = None;
        }
    }

    /// Locks the controller without blocking: while a job is streaming the job thread
    /// holds it, and a jog/home/frame request must fail fast rather than freeze or queue.
    pub fn controller(&self) -> Result<MutexGuard<'_, Box<dyn Controller>>, String> {
        match self.controller.try_lock() {
            Ok(guard) => Ok(guard),
            Err(TryLockError::WouldBlock) => {
                Err("The machine is busy (a job is running). Pause or stop it first.".to_string())
            }
            Err(TryLockError::Poisoned(_)) => Err(POISONED.to_string()),
        }
    }

    /// Starts the single explicit discovery scan. A scan is never started automatically.
    pub fn begin_discovery(&self) -> Result<DiscoveryScan, String> {
        let mut active = lock(&self.discovery)?;
        if active.is_some() {
            return Err(
                "A network search is already running. Wait for it to finish or cancel it."
                    .to_string(),
            );
        }
        let id = NEXT_DISCOVERY_ID.fetch_add(1, Ordering::SeqCst);
        let cancel = Arc::new(AtomicBool::new(false));
        *active = Some(ActiveDiscovery {
            id,
            cancel: cancel.clone(),
        });
        Ok(DiscoveryScan { id, cancel })
    }

    /// Asks the current scan to stop scheduling new probes. In-flight short probes finish.
    pub fn cancel_discovery(&self) {
        if let Ok(active) = self.discovery.lock() {
            if let Some(current) = active.as_ref() {
                current.cancel.store(true, Ordering::SeqCst);
            }
        }
    }

    /// Clears the scan record, but only if it still belongs to `id`.
    pub fn finish_discovery(&self, id: u64) {
        if let Ok(mut active) = self.discovery.lock() {
            if active.as_ref().map(|current| current.id) == Some(id) {
                *active = None;
            }
        }
    }

    /// True while a scan record exists, including the short time in-flight probes need to stop
    /// after the user cancels. Connecting is refused during that window.
    ///
    /// A poisoned lock is treated as active: the scan record can no longer be inspected or
    /// cleared, so failing open here would let a connection race probes we cannot observe.
    pub fn discovery_active(&self) -> bool {
        self.discovery
            .lock()
            .map(|active| active.is_some())
            .unwrap_or(true)
    }
}

/// A fresh Send to Laser token. Two UUIDv4 values provide about 244 random bits, well above
/// the 128-bit minimum, without adding a cryptography dependency.
pub(crate) fn new_send_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

/// A fingerprint of everything that influences generated G-code.
pub fn fingerprint(project: &ProjectFile) -> u64 {
    let mut hasher = DefaultHasher::new();
    serde_json::to_string(project)
        .unwrap_or_default()
        .hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
pub(crate) fn install_test_job(state: &AppState, start_from: StartFrom) -> ProjectFile {
    use makerlaser_common::{LayerKind, Path2D, WorkspaceObject};

    let mut project = default_project();
    let layer = project
        .layers
        .iter()
        .find(|l| l.kind == LayerKind::Cut)
        .unwrap()
        .id;
    let square = Path2D::new(
        vec![
            makerlaser_common::Point2::new(10.0, 20.0),
            makerlaser_common::Point2::new(40.0, 20.0),
            makerlaser_common::Point2::new(40.0, 60.0),
            makerlaser_common::Point2::new(10.0, 60.0),
        ],
        true,
    );
    let mut object = WorkspaceObject::new_vector("sq", vec![square], 0);
    object.layer_id = Some(layer);
    project.objects.push(object);
    project.settings.start_from = start_from;
    project.settings.job_origin = JobOrigin::Center;

    *state.project.lock().unwrap() = project.clone();
    *state.generated.lock().unwrap() = Some(GeneratedJob {
        lines: vec![
            "G21".to_string(),
            "G90".to_string(),
            "M5".to_string(),
            "G0 X10 Y20".to_string(),
            "M4 S100".to_string(),
            "M5".to_string(),
            "M2".to_string(),
        ],
        safety: SafetyReport::default(),
        fingerprint: fingerprint(&project),
    });
    project
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_changes_when_the_project_changes() {
        let mut p = default_project();
        let before = fingerprint(&p);
        assert_eq!(before, fingerprint(&p));
        p.layers[0].power_percent += 1.0;
        assert_ne!(before, fingerprint(&p));
    }

    #[test]
    fn clearing_the_user_origin_forgets_it() {
        let state = AppState::default();
        *state.user_origin.lock().unwrap() = Some((1.0, 2.0));
        state.clear_user_origin();
        assert!(state.user_origin.lock().unwrap().is_none());
    }

    #[test]
    fn controller_lock_fails_fast_when_busy() {
        let state = AppState::default();
        let _held = state.controller.lock().unwrap();
        let err = state.controller().err().expect("must not block");
        assert!(err.contains("busy"));
    }

    #[test]
    fn only_one_discovery_scan_can_run_and_cancelling_keeps_it_active_until_it_stops() {
        let state = AppState::default();
        let first = state.begin_discovery().unwrap();
        assert!(state.discovery_active());
        assert!(state.begin_discovery().is_err());

        state.cancel_discovery();
        assert!(first.cancel.load(Ordering::SeqCst));
        // In-flight probes are still finishing, so connecting must stay blocked.
        assert!(state.discovery_active());
        assert!(state.begin_discovery().is_err());

        state.finish_discovery(first.id);
        assert!(!state.discovery_active());
        let second = state.begin_discovery().unwrap();
        assert_ne!(first.id, second.id);
        state.finish_discovery(first.id); // a late finish from the old scan must not clear the new one
        assert!(state.discovery_active());
        state.finish_discovery(second.id);
        assert!(!state.discovery_active());
    }

    #[test]
    fn a_poisoned_discovery_record_fails_closed() {
        let state = AppState::default();
        let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = state.discovery.lock().unwrap();
            panic!("poison the discovery record");
        }));
        assert!(poisoned.is_err());
        assert!(
            state.discovery_active(),
            "an unreadable scan record must keep connecting blocked"
        );
    }
}
