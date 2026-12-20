//! Local monitor discovery and brightness control behind a mockable boundary.

#[cfg(windows)]
mod windows_display;
#[cfg(windows)]
pub(crate) use windows_display::watch_displays;

#[derive(Clone, Copy, Debug)]
pub(crate) struct BrightnessRange {
    pub min: u32,
    pub current: u32,
    pub max: u32,
}

pub(crate) struct Monitor {
    pub id: String,
    pub name: Option<String>,
    pub internal: bool,
    pub range: Option<BrightnessRange>,
}

pub(crate) trait MonitorBrightness: Send + Sync {
    fn monitors(&self) -> Result<Vec<Monitor>, String>;
    fn set_percent(&self, id: &str, percent: u8) -> Result<u8, String>;
}

pub(crate) struct SystemMonitorBrightness;

impl MonitorBrightness for SystemMonitorBrightness {
    fn monitors(&self) -> Result<Vec<Monitor>, String> {
        #[cfg(windows)]
        {
            windows_display::monitors()
        }
        #[cfg(not(windows))]
        Ok(Vec::new())
    }

    fn set_percent(&self, id: &str, percent: u8) -> Result<u8, String> {
        if !super::real_os_effects_armed() {
            return Err("real brightness changes are not armed".into());
        }
        #[cfg(windows)]
        {
            windows_display::set_percent(id, percent)
        }
        #[cfg(not(windows))]
        {
            let _ = (id, percent);
            Err("monitor brightness is unavailable on this platform".into())
        }
    }
}

impl BrightnessRange {
    pub fn percent(self) -> Option<u8> {
        let span = u64::from(self.max.checked_sub(self.min)?);
        if span == 0 {
            return None;
        }
        let value = u64::from(self.current.clamp(self.min, self.max) - self.min);
        Some(((value * 100 + span / 2) / span) as u8)
    }

    #[cfg(any(windows, test))]
    fn value(self, percent: u8) -> u32 {
        let span = u64::from(self.max.saturating_sub(self.min));
        self.min + ((span * u64::from(percent.min(100)) + 50) / 100) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_scales_in_both_directions() {
        let range = BrightnessRange {
            min: 20,
            current: 60,
            max: 180,
        };
        assert_eq!(range.percent(), Some(25));
        assert_eq!(range.value(25), 60);
        assert_eq!(range.value(0), 20);
        assert_eq!(range.value(100), 180);
        assert_eq!(BrightnessRange { max: 20, ..range }.percent(), None);
        assert_eq!(
            BrightnessRange {
                min: 0,
                current: u32::MAX,
                max: u32::MAX
            }
            .percent(),
            Some(100)
        );
    }
}
