//! Which screens are on and how they are arranged, behind a mockable boundary.

#[cfg(windows)]
mod windows_config;

use serde::{Deserialize, Serialize};

/// The four choices of the Windows + P menu.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Topology {
    /// Only the PC's own screen.
    Internal,
    /// The same picture on every screen.
    Clone,
    /// One desktop across all screens.
    Extend,
    /// Only the second screen.
    External,
}

/// Where an active screen sits on the desktop, and its mode.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Refresh rate as a fraction; 0/0 lets Windows choose.
    pub refresh: (u32, u32),
    pub rotation: i32,
    pub scaling: i32,
    /// Screens with the same number show the same picture.
    pub group: u32,
}

/// A connected screen; `placement` is `None` while it is off.
#[derive(Clone, Debug)]
pub(crate) struct Output {
    /// Stable across restarts and reconnects to the same port.
    pub id: String,
    pub name: Option<String>,
    pub internal: bool,
    pub placement: Option<Placement>,
}

/// Screens to leave on. `None` asks Windows for the best mode and position.
pub(crate) type Layout = Vec<(String, Option<Placement>)>;

pub(crate) trait DisplayControl: Send + Sync {
    /// Every connected screen. Read-only.
    fn outputs(&self) -> Result<Vec<Output>, String>;
    /// The Windows + P choice in effect, when Windows can tell.
    fn topology(&self) -> Option<Topology>;
    fn set_topology(&self, topology: Topology) -> Result<(), String>;
    /// Turn exactly these screens on, for now. Checked by Windows before
    /// anything changes.
    fn apply(&self, layout: &Layout) -> Result<(), String>;
    /// Make the layout in use the one Windows returns to after a restart.
    fn save(&self) -> Result<(), String>;
}

pub(crate) struct SystemDisplays;

impl DisplayControl for SystemDisplays {
    fn outputs(&self) -> Result<Vec<Output>, String> {
        #[cfg(windows)]
        {
            windows_config::outputs()
        }
        #[cfg(not(windows))]
        Ok(Vec::new())
    }

    fn topology(&self) -> Option<Topology> {
        #[cfg(windows)]
        {
            windows_config::topology()
        }
        #[cfg(not(windows))]
        None
    }

    fn set_topology(&self, topology: Topology) -> Result<(), String> {
        armed()?;
        #[cfg(windows)]
        {
            windows_config::set_topology(topology)
        }
        #[cfg(not(windows))]
        {
            let _ = topology;
            Err("display switching is unavailable on this platform".into())
        }
    }

    fn apply(&self, layout: &Layout) -> Result<(), String> {
        armed()?;
        #[cfg(windows)]
        {
            windows_config::apply(layout)
        }
        #[cfg(not(windows))]
        {
            let _ = layout;
            Err("display switching is unavailable on this platform".into())
        }
    }

    fn save(&self) -> Result<(), String> {
        armed()?;
        #[cfg(windows)]
        {
            windows_config::save()
        }
        #[cfg(not(windows))]
        Err("display switching is unavailable on this platform".into())
    }
}

fn armed() -> Result<(), String> {
    if super::real_os_effects_armed() {
        return Ok(());
    }
    Err("real display changes are not armed".into())
}
