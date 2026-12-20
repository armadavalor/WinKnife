//! Persisted taskbar appearance and the worker that owns the live override.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};

use crate::core::db::Database;
use crate::core::error::Result;
use crate::core::module::{ModuleCapabilities, ModuleCategory, ModuleManifest, ToolModule};
use crate::core::platform::taskbar::{
    AccentPolicy, TaskbarPlatform, TaskbarSupport, UnsupportedTaskbar,
};
use crate::core::platform::{ProcessProbe, StubProcessProbe};
use crate::core::settings;

const ID: &str = "taskbar-style";

/// Appearance modes shared by the settings store and the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskbarMode {
    Normal,
    Clear,
    Opaque,
    Blur,
    Acrylic,
}

impl TaskbarMode {
    fn policy(self, [r, g, b, a]: [u8; 4]) -> AccentPolicy {
        let (state, alpha) = match self {
            Self::Normal => return AccentPolicy::default(),
            Self::Clear => (2, 0),
            Self::Opaque => (1, u8::MAX),
            Self::Blur => (3, a),
            // Explorer requires a nonzero acrylic tint alpha.
            Self::Acrylic => (4, a.max(1)),
        };
        AccentPolicy {
            state,
            gradient_color: u32::from_le_bytes([r, g, b, alpha]),
            ..AccentPolicy::default()
        }
    }
}

/// The optional maximized mode shares the default mode's tint and opacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TaskbarSettings {
    pub enabled: bool,
    pub mode: TaskbarMode,
    pub rgba: [u8; 4],
    pub maximized_mode: Option<TaskbarMode>,
}

impl Default for TaskbarSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: TaskbarMode::Clear,
            rgba: [32, 32, 32, 192],
            maximized_mode: None,
        }
    }
}

impl TaskbarSettings {
    fn mode_for(self, maximized: bool) -> TaskbarMode {
        if maximized {
            self.maximized_mode.unwrap_or(self.mode)
        } else {
            self.mode
        }
    }
}

/// Persisted preferences and the current platform status.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskbarStatus {
    pub settings: TaskbarSettings,
    pub support: TaskbarSupport,
    pub conflict: bool,
    pub apply_failed: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Worker {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

#[derive(Default)]
struct RuntimeState {
    worker: Option<Worker>,
    closing: bool,
    installer_count: usize,
}

/// Owns the worker and serializes preference changes with application exit.
pub struct TaskbarStyle {
    platform: Arc<dyn TaskbarPlatform>,
    processes: Arc<dyn ProcessProbe>,
    settings: Arc<Mutex<TaskbarSettings>>,
    failed: Arc<AtomicBool>,
    runtime: Mutex<RuntimeState>,
}

impl TaskbarStyle {
    fn new(platform: Arc<dyn TaskbarPlatform>, processes: Arc<dyn ProcessProbe>) -> Self {
        Self {
            platform,
            processes,
            settings: Arc::new(Mutex::new(TaskbarSettings::default())),
            failed: Arc::new(AtomicBool::new(false)),
            runtime: Mutex::new(RuntimeState::default()),
        }
    }

    /// Use the native platform only in a normal, armed Windows app run.
    pub fn build(db: &Database, dry_run: bool) -> Self {
        #[cfg(windows)]
        if !dry_run && crate::core::platform::real_os_effects_armed() {
            let platform: Arc<dyn TaskbarPlatform> =
                match crate::core::platform::taskbar::WindowsTaskbar::new() {
                    Some(platform) => Arc::new(platform),
                    None => Arc::new(UnsupportedTaskbar),
                };
            return Self::load(
                db,
                platform,
                Arc::new(crate::core::platform::SystemProcessProbe),
            );
        }

        #[cfg(not(windows))]
        let _ = dry_run;
        Self::load(db, Arc::new(UnsupportedTaskbar), Arc::new(StubProcessProbe::none()))
    }

    fn load(db: &Database, platform: Arc<dyn TaskbarPlatform>, processes: Arc<dyn ProcessProbe>) -> Self {
        let service = Self::new(platform, processes);
        match db.with(|conn| settings::get_module(conn, ID)) {
            Ok(Some(options)) => service.configure(&mut lock(&service.runtime), options),
            Ok(None) => {}
            Err(err) => tracing::warn!(error = %err, "could not load taskbar style settings"),
        }
        service
    }

    /// Read current settings and check for competing taskbar software.
    pub fn status(&self) -> TaskbarStatus {
        TaskbarStatus {
            settings: *lock(&self.settings),
            support: self.platform.support(),
            conflict: self.processes.is_running("TranslucentTB.exe"),
            apply_failed: self.failed.load(Ordering::Relaxed),
        }
    }

    /// Save and apply the preferences as one serialized operation.
    pub fn save(&self, db: &Database, options: TaskbarSettings) -> Result<TaskbarStatus> {
        let mut runtime = lock(&self.runtime);
        if !runtime.closing {
            db.with(|conn| settings::set_module(conn, ID, &options))?;
            self.configure(&mut runtime, options);
        }
        Ok(self.status())
    }

    fn configure(&self, runtime: &mut RuntimeState, options: TaskbarSettings) {
        *lock(&self.settings) = options;
        if !options.enabled || self.platform.support() == TaskbarSupport::Unsupported {
            stop_worker(runtime);
            self.failed.store(false, Ordering::Relaxed);
            return;
        }
        if runtime.installer_count != 0 || runtime.worker.is_some() {
            return;
        }

        let platform = Arc::clone(&self.platform);
        let settings = Arc::clone(&self.settings);
        let failed = Arc::clone(&self.failed);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        self.failed.store(false, Ordering::Relaxed);
        match std::thread::Builder::new()
            .name(ID.to_owned())
            .spawn(move || {
                let mut styled = false;
                platform.watch(&mut || {
                    let options = *lock(&settings);
                    if stopping.load(Ordering::Relaxed) || !options.enabled {
                        return false;
                    }
                    let maximized = options.maximized_mode.is_some() && platform.has_maximized_window();
                    let mode = options.mode_for(maximized);
                    if mode == TaskbarMode::Normal {
                        if styled {
                            platform.restore();
                            styled = false;
                        }
                        failed.store(false, Ordering::Relaxed);
                    } else {
                        styled = true;
                        failed.store(!platform.apply(mode.policy(options.rgba)), Ordering::Relaxed);
                    }
                    true
                });
                if styled {
                    platform.restore();
                }
            }) {
            Ok(thread) => runtime.worker = Some(Worker { stop, thread }),
            Err(err) => {
                self.failed.store(true, Ordering::Relaxed);
                tracing::warn!(error = %err, "could not start the taskbar style worker");
            }
        }
    }

    /// The Windows updater can exit without a Tauri run event.
    pub(crate) fn pause_for_installer(&self) {
        let mut runtime = lock(&self.runtime);
        runtime.installer_count += 1;
        stop_worker(&mut runtime);
    }

    /// Reapply the current preferences if the installer could not start.
    pub(crate) fn resume_after_installer_failure(&self) {
        let mut runtime = lock(&self.runtime);
        runtime.installer_count -= 1;
        if !runtime.closing && runtime.installer_count == 0 {
            let options = *lock(&self.settings);
            self.configure(&mut runtime, options);
        }
    }

    /// Restore the shell before Tauri exits and prevent late IPC from rearming it.
    pub fn shutdown(&self) {
        let mut runtime = lock(&self.runtime);
        runtime.closing = true;
        stop_worker(&mut runtime);
    }
}

impl Drop for TaskbarStyle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn stop_worker(runtime: &mut RuntimeState) {
    if let Some(worker) = runtime.worker.take() {
        worker.stop.store(true, Ordering::Relaxed);
        if worker.thread.join().is_err() {
            tracing::warn!("the taskbar style worker panicked");
        }
    }
}

/// The settings-only tool entry.
#[derive(Default)]
pub struct TaskbarStyleModule;

impl ToolModule for TaskbarStyleModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: ID.to_owned(),
            name: "Taskbar style".to_owned(),
            description: "Make the Windows taskbar clear, tinted, blurred or acrylic.".to_owned(),
            icon: "settings".to_owned(),
            category: ModuleCategory::System,
            capabilities: ModuleCapabilities {
                has_settings: true,
                ..ModuleCapabilities::NONE
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_states_and_abgr_follow_the_selected_mode() {
        let rgba = [0x12, 0x34, 0x56, 0x78];
        for (mode, state, color) in [
            (TaskbarMode::Normal, 0, 0),
            (TaskbarMode::Opaque, 1, 0xff56_3412),
            (TaskbarMode::Clear, 2, 0x0056_3412),
            (TaskbarMode::Blur, 3, 0x7856_3412),
            (TaskbarMode::Acrylic, 4, 0x7856_3412),
        ] {
            assert_eq!(
                mode.policy(rgba),
                AccentPolicy {
                    state,
                    gradient_color: color,
                    ..AccentPolicy::default()
                }
            );
        }
        assert_eq!(TaskbarMode::Acrylic.policy([0; 4]).gradient_color, 0x0100_0000);
    }

    #[test]
    fn maximized_override_is_optional_and_only_applies_when_maximized() {
        let mut settings = TaskbarSettings::default();
        assert_eq!(settings.mode_for(true), TaskbarMode::Clear);
        settings.maximized_mode = Some(TaskbarMode::Normal);
        assert_eq!(settings.mode_for(false), TaskbarMode::Clear);
        assert_eq!(settings.mode_for(true), TaskbarMode::Normal);
    }

    #[test]
    fn installer_pause_and_shutdown_restore_the_taskbar() {
        use std::sync::mpsc::{channel, Sender};
        use std::time::Duration;

        struct Recorder(Sender<AccentPolicy>);

        impl TaskbarPlatform for Recorder {
            fn support(&self) -> TaskbarSupport {
                TaskbarSupport::Supported
            }

            fn watch(&self, refresh: &mut dyn FnMut() -> bool) {
                while refresh() {
                    std::thread::park_timeout(Duration::from_millis(5));
                }
            }

            fn has_maximized_window(&self) -> bool {
                true
            }

            fn apply(&self, policy: AccentPolicy) -> bool {
                self.0.send(policy).is_ok()
            }

            fn restore(&self) {
                let _ = self.0.send(AccentPolicy::default());
            }
        }

        let (sender, receiver) = channel();
        let service = TaskbarStyle::new(
            Arc::new(Recorder(sender)),
            Arc::new(StubProcessProbe::none()),
        );
        let options = TaskbarSettings {
            enabled: true,
            maximized_mode: Some(TaskbarMode::Opaque),
            ..TaskbarSettings::default()
        };
        service.configure(&mut lock(&service.runtime), options);
        assert_eq!(
            receiver.recv_timeout(Duration::from_secs(2)).expect("style applied"),
            TaskbarMode::Opaque.policy(options.rgba),
        );
        service.pause_for_installer();
        assert_eq!(receiver.try_iter().last(), Some(AccentPolicy::default()));
        assert!(lock(&service.runtime).worker.is_none());

        service.resume_after_installer_failure();
        assert_eq!(
            receiver
                .recv_timeout(Duration::from_secs(2))
                .expect("style reapplied"),
            TaskbarMode::Opaque.policy(options.rgba),
        );
        service.shutdown();
        assert_eq!(receiver.try_iter().last(), Some(AccentPolicy::default()));
        assert!(lock(&service.runtime).worker.is_none());
    }

    #[test]
    fn defaults_are_disabled_and_unsupported_platform_is_a_status() {
        let service = TaskbarStyle::new(
            Arc::new(UnsupportedTaskbar),
            Arc::new(StubProcessProbe::running(["TranslucentTB.exe"])),
        );
        assert!(!service.status().settings.enabled);
        let options = TaskbarSettings { enabled: true, ..TaskbarSettings::default() };
        service.configure(&mut lock(&service.runtime), options);
        let status = service.status();
        assert_eq!(status.settings, options);
        assert_eq!(status.support, TaskbarSupport::Unsupported);
        assert!(status.conflict);
        assert!(!status.apply_failed);
        assert!(lock(&service.runtime).worker.is_none());
    }
}
