//! Local monitor discovery and brightness control behind a mockable boundary.

#[cfg(windows)]
mod windows_display;
#[cfg(windows)]
pub(crate) use windows_display::watch_displays;

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub(crate) struct BrightnessRange {
    pub min: u32,
    pub current: u32,
    pub max: u32,
}

pub(crate) struct Monitor {
    pub id: String,
    pub name: Option<String>,
    pub internal: bool,
    pub connection_known: bool,
    pub range: Option<BrightnessRange>,
    pub contrast: Option<BrightnessRange>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Brightness,
    Contrast,
}

#[derive(Clone, Copy)]
pub(crate) enum TargetValue {
    Percent(u8),
    Raw(u32),
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorCapabilities {
    mccs_version: Option<String>,
    vcp_codes: Vec<String>,
}

pub(crate) trait MonitorBrightness: Send + Sync {
    fn monitors(&self) -> Result<Vec<Monitor>, String>;
    fn write(&self, id: &str, control: Control, target: TargetValue) -> Result<u8, String>;
    fn capabilities(&self, id: &str) -> Option<MonitorCapabilities>;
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

    fn write(&self, id: &str, control: Control, target: TargetValue) -> Result<u8, String> {
        if !super::real_os_effects_armed() {
            return Err("real brightness changes are not armed".into());
        }
        #[cfg(windows)]
        {
            windows_display::write(id, control, target)
        }
        #[cfg(not(windows))]
        {
            let _ = (id, control, target);
            Err("monitor brightness is unavailable on this platform".into())
        }
    }
    fn capabilities(&self, id: &str) -> Option<MonitorCapabilities> {
        #[cfg(windows)]
        {
            windows_display::capabilities(id).ok()
        }
        #[cfg(not(windows))]
        {
            let _ = id;
            None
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
    pub(crate) fn target(self, target: TargetValue) -> Result<u32, String> {
        let value = match target {
            TargetValue::Percent(percent) if percent <= 100 => self.value(percent),
            TargetValue::Raw(value) => value,
            TargetValue::Percent(_) => return Err("display percentage is outside 0–100".into()),
        };
        if self.percent().is_none()
            || !(self.min..=self.max).contains(&value)
            || !(self.min..=self.max).contains(&self.current)
        {
            return Err("display value is outside its current hardware range".into());
        }
        Ok(value)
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
        assert_eq!(range.target(TargetValue::Percent(25)), Ok(60));
        assert_eq!(range.target(TargetValue::Raw(61)), Ok(61));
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
