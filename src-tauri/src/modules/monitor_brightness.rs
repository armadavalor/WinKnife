//! Read-only monitor listing and user-initiated hardware brightness changes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use serde::Serialize;

use crate::core::module::{ModuleCapabilities, ModuleCategory, ModuleManifest, ToolModule};
use crate::core::platform::monitor_brightness::MonitorBrightness;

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

/// One display and its brightness, if the hardware can be controlled.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorBrightnessRow {
    id: String,
    name: String,
    number: usize,
    internal: bool,
    percent: Option<u8>,
}

/// Serializes user-initiated writes to each monitor.
pub struct MonitorBrightnessService {
    platform: Box<dyn MonitorBrightness>,
    read_only: bool,
    writes: Mutex<HashMap<String, Weak<Mutex<()>>>>,
}

impl MonitorBrightnessService {
    pub(crate) fn new(platform: Box<dyn MonitorBrightness>, read_only: bool) -> Self {
        Self { platform, read_only, writes: Mutex::default() }
    }

    pub(crate) fn list(&self) -> Result<Vec<MonitorBrightnessRow>, String> {
        Ok(self.platform.monitors()?.into_iter().enumerate().map(|(index, monitor)| {
            let number = index + 1;
            let name = monitor.name.filter(|name| {
                !name.trim().is_empty() && !name.eq_ignore_ascii_case("Generic PnP Monitor")
            }).unwrap_or_else(|| format!("Display {number}"));
            MonitorBrightnessRow {
                id: monitor.id,
                name,
                number,
                internal: monitor.internal,
                percent: monitor.range.and_then(|range| range.percent()),
            }
        }).collect())
    }

    pub(crate) fn set(&self, id: &str, percent: u8) -> Result<u8, String> {
        if self.read_only || percent > 100 {
            return Err("brightness change is disabled or outside 0–100".into());
        }
        let lock = {
            let mut writes = self.writes.lock().map_err(|e| e.to_string())?;
            writes.retain(|_, lock| lock.strong_count() != 0);
            if let Some(lock) = writes.get(id).and_then(Weak::upgrade) {
                lock
            } else {
                let lock = Arc::new(Mutex::new(()));
                writes.insert(id.to_owned(), Arc::downgrade(&lock));
                lock
            }
        };
        let _write = lock.lock().map_err(|e| e.to_string())?;
        self.platform.set_percent(id, percent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::platform::monitor_brightness::{BrightnessRange, Monitor};

    struct Fake;

    impl MonitorBrightness for Fake {
        fn monitors(&self) -> Result<Vec<Monitor>, String> {
            Ok(vec![
                Monitor { id: "one".into(), name: Some("Panel".into()), internal: true,
                    range: Some(BrightnessRange { min: 0, current: 40, max: 100 }) },
                Monitor { id: "two".into(), name: Some("Generic PnP Monitor".into()), internal: false,
                    range: None },
            ])
        }

        fn set_percent(&self, id: &str, percent: u8) -> Result<u8, String> {
            assert_eq!(id, "one");
            Ok(percent)
        }
    }

    #[test]
    fn listing_keeps_uncontrollable_displays_and_falls_back_to_number() {
        let service = MonitorBrightnessService::new(Box::new(Fake), false);
        let rows = service.list().unwrap();
        assert_eq!(rows[0].name, "Panel");
        assert_eq!(rows[0].percent, Some(40));
        assert_eq!(rows[1].name, "Display 2");
        assert_eq!(rows[1].percent, None);
        assert_eq!(service.set("one", 65), Ok(65));
        assert!(service.set("two", 101).is_err());
    }
}
