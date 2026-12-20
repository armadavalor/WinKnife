//! Display controls, persisted profiles and reversible hardware changes.

use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::core::{db::Database, settings};

use crate::core::module::{ModuleCapabilities, ModuleCategory, ModuleManifest, ToolModule};
use crate::core::platform::monitor_brightness::{
    BrightnessRange, Control, Monitor, MonitorBrightness, MonitorCapabilities, TargetValue,
};

/// Sidebar entry for the hardware brightness page.
#[derive(Default)]
pub struct MonitorBrightnessModule;

impl ToolModule for MonitorBrightnessModule {
    fn id(&self) -> &'static str {
        "monitor-brightness"
    }

    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: self.id().into(),
            name: "Monitor brightness".into(),
            description: "Adjust the brightness of connected displays.".into(),
            icon: "panels".into(),
            category: ModuleCategory::System,
            capabilities: ModuleCapabilities {
                has_scan: false,
                has_execute: false,
                has_settings: false,
            },
        }
    }
}

/// One display and its available hardware controls.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorBrightnessRow {
    id: String,
    name: String,
    number: usize,
    internal: bool,
    connection_known: bool,
    ddc_responded: bool,
    percent: Option<u8>,
    contrast_percent: Option<u8>,
    brightness_range: Option<BrightnessRange>,
    contrast_range: Option<BrightnessRange>,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
struct ProfileValues {
    brightness: Option<u8>,
    contrast: Option<u8>,
}

/// A saved profile and its stable display identifiers.
#[derive(Clone, Deserialize, Serialize)]
pub struct BrightnessProfile {
    id: String,
    name: String,
    displays: HashMap<String, ProfileValues>,
}

/// Persisted profiles and availability of the current undo snapshot.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrightnessProfiles {
    profiles: Vec<BrightnessProfile>,
    can_undo: bool,
}

/// Counts for the controls affected by a single profile operation.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrightnessBatch {
    applied: usize,
    skipped: usize,
    failed: usize,
    can_undo: bool,
}

type Snapshot = Vec<(String, Control, u32)>;

#[derive(Default)]
struct CapabilityCache {
    generation: u64,
    pending: HashSet<String>,
    cached: HashMap<String, Option<MonitorCapabilities>>,
}

const PROFILE_MODULE: &str = "monitor-brightness";

/// Owns the write lock and the raw snapshot for one-click profile undo.
pub struct MonitorBrightnessService {
    platform: Arc<dyn MonitorBrightness>,
    read_only: bool,
    undo: Mutex<Snapshot>,
    capabilities: Arc<Mutex<CapabilityCache>>,
}

fn usable(range: Option<BrightnessRange>) -> Option<BrightnessRange> {
    range.filter(|range| range.percent().is_some() && (range.min..=range.max).contains(&range.current))
}

fn controls(monitor: &Monitor) -> [(Control, Option<BrightnessRange>); 2] {
    [
        (Control::Brightness, usable(monitor.range)),
        (Control::Contrast, usable(monitor.contrast).filter(|_| !monitor.internal)),
    ]
}

fn snapshot(monitors: &[Monitor]) -> Snapshot {
    monitors
        .iter()
        .flat_map(|monitor| controls(monitor).into_iter().filter_map(|(control, range)| {
            Some((monitor.id.clone(), control, range?.current))
        }))
        .collect()
}

fn built_in(id: &str) -> Option<ProfileValues> {
    let (brightness, contrast) = match id {
        "game" => (100, Some(50)),
        "reading" => (60, None),
        "night" | "25" => (25, None),
        "50" => (50, None),
        "75" => (75, None),
        "100" => (100, None),
        _ => return None,
    };
    Some(ProfileValues { brightness: Some(brightness), contrast })
}

impl MonitorBrightnessService {
    pub(crate) fn new(platform: Arc<dyn MonitorBrightness>, read_only: bool) -> Self {
        Self {
            platform,
            read_only,
            undo: Mutex::default(),
            capabilities: Arc::default(),
        }
    }

    pub(crate) fn list(&self) -> Result<Vec<MonitorBrightnessRow>, String> {
        let _guard = self.undo.lock().map_err(|e| e.to_string())?;
        Ok(self.platform.monitors()?.into_iter().enumerate().map(|(index, monitor)| {
            let number = index + 1;
            let [(_, brightness_range), (_, contrast_range)] = controls(&monitor);
            let name = monitor.name.filter(|name| {
                !name.trim().is_empty() && !name.eq_ignore_ascii_case("Generic PnP Monitor")
            }).unwrap_or_else(|| format!("Display {number}"));
            MonitorBrightnessRow {
                id: monitor.id,
                name,
                number,
                internal: monitor.internal,
                connection_known: monitor.connection_known,
                ddc_responded: !monitor.internal && (monitor.range.is_some() || monitor.contrast.is_some()),
                percent: brightness_range.and_then(BrightnessRange::percent),
                contrast_percent: contrast_range.and_then(BrightnessRange::percent),
                brightness_range,
                contrast_range,
            }
        }).collect())
    }

    fn ensure_writable(&self) -> Result<(), String> {
        if self.read_only {
            return Err("display changes are disabled".into());
        }
        Ok(())
    }

    pub(crate) fn set(&self, id: &str, control: Control, percent: u8) -> Result<u8, String> {
        self.ensure_writable()?;
        if percent > 100 {
            return Err("display percentage is outside 0–100".into());
        }
        let _guard = self.undo.lock().map_err(|e| e.to_string())?;
        self.platform.write(id, control, TargetValue::Percent(percent))
    }

    pub(crate) fn profiles(&self, db: &Database) -> Result<BrightnessProfiles, String> {
        let undo = self.undo.lock().map_err(|e| e.to_string())?;
        Ok(BrightnessProfiles {
            profiles: load_profiles(db)?,
            can_undo: !undo.is_empty(),
        })
    }

    pub(crate) fn save(&self, db: &Database, name: &str) -> Result<BrightnessProfile, String> {
        self.ensure_writable()?;
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
            return Err("profile name must contain 1–80 printable characters".into());
        }
        let _guard = self.undo.lock().map_err(|e| e.to_string())?;
        let displays: HashMap<_, _> = self.platform.monitors()?.iter().filter_map(|monitor| {
            let [(_, brightness), (_, contrast)] = controls(monitor);
            let values = ProfileValues {
                brightness: brightness.and_then(BrightnessRange::percent),
                contrast: contrast.and_then(BrightnessRange::percent),
            };
            (values.brightness.is_some() || values.contrast.is_some()).then(|| (monitor.id.clone(), values))
        }).collect();
        if displays.is_empty() {
            return Err("no adjustable display values to save".into());
        }
        let profile = BrightnessProfile { id: uuid::Uuid::new_v4().to_string(), name: name.into(), displays };
        db.with(|conn| {
            let mut profiles: Vec<BrightnessProfile> =
                settings::get_module(conn, PROFILE_MODULE)?.unwrap_or_default();
            profiles.push(profile.clone());
            settings::set_module(conn, PROFILE_MODULE, &profiles)
        }).map_err(|error| error.to_string())?;
        Ok(profile)
    }

    pub(crate) fn apply(&self, db: &Database, id: &str) -> Result<BrightnessBatch, String> {
        self.ensure_writable()?;
        let mut undo = self.undo.lock().map_err(|e| e.to_string())?;
        let preset = built_in(id);
        let profile = if preset.is_some() {
            None
        } else {
            Some(load_profiles(db)?.into_iter().find(|profile| profile.id == id)
                .ok_or_else(|| "unknown display profile".to_owned())?)
        };
        let monitors = self.platform.monitors()?;
        let mut result = BrightnessBatch::default();
        if let Some(profile) = &profile {
            for (id, values) in &profile.displays {
                if !monitors.iter().any(|monitor| &monitor.id == id) {
                    result.skipped += usize::from(values.brightness.is_some()) + usize::from(values.contrast.is_some());
                }
            }
        }
        let mut writes = Vec::new();
        for monitor in &monitors {
            let Some(values) = preset.or_else(|| profile.as_ref()?.displays.get(&monitor.id).copied()) else {
                continue;
            };
            let desired = [values.brightness, values.contrast];
            for ((control, range), value) in controls(monitor).into_iter().zip(desired) {
                if let Some(value) = value {
                    if range.is_some() {
                        writes.push((&monitor.id, control, value));
                    } else {
                        result.skipped += 1;
                    }
                }
            }
        }
        if !writes.is_empty() {
            // Read every connected control before the first write. Retain raw values
            // so undo can restore values that round to the same percentage.
            *undo = snapshot(&monitors);
            for (id, control, value) in writes {
                if self.write_batch(id, control, TargetValue::Percent(value)) {
                    result.applied += 1;
                } else {
                    result.failed += 1;
                }
            }
        }
        result.can_undo = !undo.is_empty();
        Ok(result)
    }

    pub(crate) fn undo(&self) -> Result<BrightnessBatch, String> {
        self.ensure_writable()?;
        let mut undo = self.undo.lock().map_err(|e| e.to_string())?;
        if undo.is_empty() {
            return Ok(BrightnessBatch::default());
        }
        let monitors = self.platform.monitors()?;
        let mut result = BrightnessBatch::default();
        undo.retain(|(id, control, value)| {
            if !monitors.iter().any(|monitor| monitor.id == *id) {
                result.skipped += 1;
            } else if self.write_batch(id, *control, TargetValue::Raw(*value)) {
                result.applied += 1;
            } else {
                result.failed += 1;
                return true;
            }
            false
        });
        result.can_undo = !undo.is_empty();
        Ok(result)
    }

    fn write_batch(&self, id: &str, control: Control, value: TargetValue) -> bool {
        match self.platform.write(id, control, value) {
            Ok(_) => true,
            Err(error) => {
                tracing::warn!(id, ?control, %error, "display profile write failed");
                false
            }
        }
    }

    pub(crate) fn clear_capabilities(&self) {
        if let Ok(mut cache) = self.capabilities.lock() {
            cache.generation = cache.generation.wrapping_add(1);
            cache.cached.clear();
        }
    }

    pub(crate) fn capabilities(&self, id: String) -> Option<MonitorCapabilities> {
        let generation = {
            let mut cache = self.capabilities.lock().ok()?;
            if let Some(value) = cache.cached.get(&id) {
                return value.clone();
            }
            // Win32 cannot cancel a DDC request. Bound the number of native calls
            // even if a monitor keeps one running beyond the UI deadline.
            if cache.pending.len() >= 4 || !cache.pending.insert(id.clone()) {
                return None;
            }
            cache.generation
        };
        let (tx, rx) = mpsc::sync_channel(1);
        let platform = Arc::clone(&self.platform);
        let cache = Arc::clone(&self.capabilities);
        let worker_id = id.clone();
        if std::thread::Builder::new().spawn(move || {
            let value = platform.capabilities(&worker_id);
            if let Ok(mut cache) = cache.lock() {
                cache.pending.remove(&worker_id);
                let _ = tx.send((cache.generation == generation, value));
            }
        }).is_err() {
            self.capabilities.lock().ok()?.pending.remove(&id);
            return None;
        }
        let value = match rx.recv_timeout(Duration::from_secs(2)) {
            Ok((true, value)) => value,
            Ok((false, _)) => return None,
            Err(_) => None,
        };
        let mut cache = self.capabilities.lock().ok()?;
        if cache.generation != generation {
            return None;
        }
        if cache.cached.len() >= 64 {
            cache.cached.clear();
        }
        cache.cached.insert(id, value.clone());
        value
    }
}

/// Read names and IDs for the native menu without querying hardware.
pub(crate) fn tray_profiles(db: &Database) -> Result<Vec<(String, String)>, String> {
    Ok(load_profiles(db)?.into_iter().map(|profile| (profile.id, profile.name)).collect())
}

fn load_profiles(db: &Database) -> Result<Vec<BrightnessProfile>, String> {
    db.with(|conn| Ok(settings::get_module(conn, PROFILE_MODULE)?.unwrap_or_default()))
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Call {
        Read,
        Write(Control, u32),
    }

    struct Fake {
        panel: Mutex<Option<(u32, u32)>>,
        calls: Mutex<Vec<Call>>,
    }

    impl MonitorBrightness for Fake {
        fn monitors(&self) -> Result<Vec<Monitor>, String> {
            self.calls.lock().unwrap().push(Call::Read);
            let range = |current| BrightnessRange { min: 0, current, max: 255 };
            let panel = *self.panel.lock().unwrap();
            let mut monitors = vec![Monitor {
                id: "other".into(),
                name: Some("Generic PnP Monitor".into()),
                internal: true,
                connection_known: true,
                range: None,
                contrast: Some(range(50)),
            }];
            if let Some((brightness, contrast)) = panel {
                monitors.push(Monitor {
                    id: "external".into(),
                    name: None,
                    internal: false,
                    connection_known: true,
                    range: Some(range(brightness)),
                    contrast: Some(range(contrast)),
                });
            }
            Ok(monitors)
        }

        fn write(&self, id: &str, control: Control, target: TargetValue) -> Result<u8, String> {
            assert_eq!(id, "external");
            let mut panel = self.panel.lock().unwrap();
            let (brightness, contrast) = panel.as_mut().unwrap();
            let current = match control {
                Control::Brightness => brightness,
                Control::Contrast => contrast,
            };
            let range = BrightnessRange { min: 0, current: *current, max: 255 };
            let value = range.target(target)?;
            self.calls.lock().unwrap().push(Call::Write(control, value));
            *current = value;
            Ok(BrightnessRange { current: value, ..range }.percent().unwrap())
        }

        fn capabilities(&self, _: &str) -> Option<MonitorCapabilities> {
            None
        }
    }

    fn fixture(read_only: bool) -> (MonitorBrightnessService, Arc<Fake>, Database) {
        let fake = Arc::new(Fake {
            panel: Mutex::new(Some((101, 137))),
            calls: Mutex::default(),
        });
        let service = MonitorBrightnessService::new(fake.clone(), read_only);
        (service, fake, Database::new(db::open_in_memory().unwrap()))
    }

    #[test]
    fn profile_takes_one_snapshot_before_writes_and_undo_restores_raw_values() {
        let (service, fake, db) = fixture(false);
        let applied = service.apply(&db, "game").unwrap();
        assert_eq!(applied.applied, 2);
        assert!(applied.can_undo);
        assert_eq!(
            *fake.calls.lock().unwrap(),
            [Call::Read, Call::Write(Control::Brightness, 255), Call::Write(Control::Contrast, 128)]
        );
        assert_eq!(*fake.panel.lock().unwrap(), Some((255, 128)));
        let restored = service.undo().unwrap();
        assert_eq!(restored.applied, 2);
        assert!(!restored.can_undo);
        assert_eq!(*fake.panel.lock().unwrap(), Some((101, 137)));
    }

    #[test]
    fn saved_profiles_persist_and_skip_unmatched_monitor_ids() {
        let (service, fake, db) = fixture(false);
        let saved = service.save(&db, "Desk").unwrap();
        let (fresh, fresh_fake, _) = fixture(false);
        let loaded = fresh.profiles(&db).unwrap();
        assert_eq!(loaded.profiles[0].id, saved.id);
        assert_eq!(loaded.profiles[0].name, "Desk");
        assert_eq!(loaded.profiles[0].displays["external"].contrast, Some(54));

        *fresh_fake.panel.lock().unwrap() = None;
        let result = fresh.apply(&db, &saved.id).unwrap();
        assert_eq!((result.applied, result.skipped, result.failed), (0, 2, 0));
        assert!(!result.can_undo);
        assert_eq!(*fresh_fake.calls.lock().unwrap(), [Call::Read]);
        assert_eq!(*fake.panel.lock().unwrap(), Some((101, 137)));
    }

    #[test]
    fn listing_keeps_uncontrollable_displays_and_hides_internal_contrast() {
        let (service, _, _) = fixture(false);
        let rows = service.list().unwrap();
        assert_eq!(rows[0].name, "Display 1");
        assert_eq!(rows[0].contrast_percent, None);
        assert_eq!(rows[1].percent, Some(40));
        assert_eq!(rows[1].contrast_percent, Some(54));
    }

    #[test]
    fn read_only_mode_refuses_all_control_and_profile_writes() {
        let (service, fake, db) = fixture(true);
        assert!(service.set("external", Control::Brightness, 60).is_err());
        assert!(service.set("external", Control::Contrast, 60).is_err());
        assert!(service.save(&db, "Desk").is_err());
        assert!(service.apply(&db, "game").is_err());
        assert!(service.undo().is_err());
        assert!(fake.calls.lock().unwrap().is_empty());
    }
}
