//! Explorer parenting, physical monitor geometry and desktop session signals.

use std::mem::size_of;
use std::path::{Component, Path, Prefix};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use serde::Serialize;
use windows::core::{w, Error, Result, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    GetLastError, SetLastError, ERROR_NOT_FOUND, ERROR_SUCCESS, HANDLE, HWND, LPARAM, LRESULT,
    POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, ScreenToClient, HDC, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONULL,
};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Power::{
    GetSystemPowerStatus, RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
    HPOWERNOTIFY, POWERBROADCAST_SETTING, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::RemoteDesktop::{
    WTSFreeMemory, WTSQuerySessionInformationW, WTSRegisterSessionNotification, WTSSessionInfoEx,
    WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION, WTSINFOEXW, WTS_CURRENT_SESSION,
    WTS_SESSIONSTATE_LOCK,
};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    DefSubclassProc, RemoveWindowSubclass, SHQueryUserNotificationState, SetWindowSubclass,
    QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

static DISPLAY_GENERATION: AtomicU32 = AtomicU32::new(0);
static SHELL_GENERATION: AtomicU32 = AtomicU32::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static LOCKED: AtomicBool = AtomicBool::new(false);
static DISPLAY_OFF: AtomicBool = AtomicBool::new(false);

const SUBCLASS_ID: usize = 0x574B_5750;

/// Require a drive-backed local path before opening any of its components.
pub(crate) fn check_local_source(path: &Path) -> std::io::Result<()> {
    let invalid = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Choose a local wallpaper folder without links.",
        )
    };
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Err(invalid());
    };
    let drive = match prefix.kind() {
        Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
        _ => return Err(invalid()),
    };
    if !matches!(components.next(), Some(Component::RootDir)) {
        return Err(invalid());
    }
    let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    let drive_type = unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) };
    if !matches!(drive_type, DRIVE_FIXED | DRIVE_RAMDISK | DRIVE_REMOVABLE) {
        return Err(invalid());
    }
    Ok(())
}

/// Publish an app-created staging directory on its existing volume.
pub(crate) fn publish_directory(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::MoveFileW;

    let from: Vec<_> = from.as_os_str().encode_wide().chain([0]).collect();
    let to: Vec<_> = to.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: both validated paths are NUL-terminated and live for the call.
    // For directories this call stays on the same volume and refuses an occupied target.
    unsafe { MoveFileW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr())) }
        .map_err(|_| std::io::Error::last_os_error())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl From<RECT> for Rect {
    fn from(rect: RECT) -> Self {
        Self {
            x: rect.left,
            y: rect.top,
            w: rect.right.saturating_sub(rect.left),
            h: rect.bottom.saturating_sub(rect.top),
        }
    }
}

pub(crate) fn virtual_desktop(monitors: &[Rect]) -> Option<(Rect, Vec<Rect>)> {
    let x = monitors.iter().map(|rect| rect.x).min()?;
    let y = monitors.iter().map(|rect| rect.y).min()?;
    let (right, bottom) =
        monitors
            .iter()
            .try_fold((i32::MIN, i32::MIN), |(right, bottom), rect| {
                Some((
                    right.max(rect.x.checked_add(rect.w)?),
                    bottom.max(rect.y.checked_add(rect.h)?),
                ))
            })?;
    let bounds = Rect {
        x,
        y,
        w: right.checked_sub(x)?,
        h: bottom.checked_sub(y)?,
    };
    let offsets = monitors
        .iter()
        .map(|rect| {
            Some(Rect {
                x: rect.x.checked_sub(x)?,
                y: rect.y.checked_sub(y)?,
                ..*rect
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some((bounds, offsets))
}

#[derive(Default)]
pub(crate) struct PauseSignals {
    pub locked: bool,
    pub screen_off: bool,
    pub battery: bool,
}

impl PauseSignals {
    pub(crate) fn should_pause(&self, pause_on_battery: bool) -> bool {
        self.locked || self.screen_off || (self.battery && pause_on_battery)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct DesktopParent {
    window: usize,
    icons: Option<usize>,
}

#[derive(Clone, Copy)]
pub(crate) struct Notifications {
    window: usize,
    power: HPOWERNOTIFY,
}

pub(crate) trait WallpaperPlatform: Send + Sync {
    fn subscribe(&self, window: HWND) -> Result<Notifications>;
    fn unsubscribe(&self, notifications: Notifications);
    fn find_parent(&self) -> Result<DesktopParent>;
    fn alive(&self, window: HWND, parent: Option<DesktopParent>) -> bool;
    fn place(&self, window: HWND, parent: DesktopParent, bounds: Rect) -> Result<()>;
    fn monitors(&self) -> Result<Vec<Rect>>;
    fn generations(&self) -> (u32, u32);
    fn dpi(&self, window: HWND) -> u32;
    /// Signals that pause every monitor at once.
    fn pause_signals(&self) -> PauseSignals;
    /// Whether a window hides the desktop, per monitor in [`Self::monitors`]
    /// order. One picture across all monitors (`spanning`) cannot rest in part,
    /// so there the window in front decides for all of them.
    fn covered(&self, spanning: bool) -> Vec<bool>;
}

pub(crate) fn place_virtual_desktop(
    platform: &dyn WallpaperPlatform,
    window: HWND,
    parent: DesktopParent,
) -> Result<Vec<Rect>> {
    let monitors = platform.monitors()?;
    let (bounds, offsets) = virtual_desktop(&monitors).ok_or_else(|| {
        Error::new(
            windows::core::HRESULT::from_win32(ERROR_NOT_FOUND.0),
            "No monitors found",
        )
    })?;
    platform.place(window, parent, bounds)?;
    Ok(offsets)
}

pub(crate) struct SystemWallpaper;

impl WallpaperPlatform for SystemWallpaper {
    fn subscribe(&self, window: HWND) -> Result<Notifications> {
        unsafe {
            let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
            if taskbar == 0 {
                return Err(Error::from_win32());
            }
            TASKBAR_CREATED.store(taskbar, Relaxed);
            LOCKED.store(session_locked()?, Relaxed);
            SetWindowSubclass(window, Some(watch), SUBCLASS_ID, 0).ok()?;
            if let Err(err) = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) {
                let _ = RemoveWindowSubclass(window, Some(watch), SUBCLASS_ID);
                return Err(err);
            }
            match RegisterPowerSettingNotification(
                HANDLE(window.0),
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            ) {
                Ok(power) => Ok(Notifications {
                    window: window.0 as usize,
                    power,
                }),
                Err(err) => {
                    let _ = WTSUnRegisterSessionNotification(window);
                    let _ = RemoveWindowSubclass(window, Some(watch), SUBCLASS_ID);
                    Err(err)
                }
            }
        }
    }

    fn unsubscribe(&self, notifications: Notifications) {
        let window = hwnd(notifications.window);
        unsafe {
            if let Err(err) = UnregisterPowerSettingNotification(notifications.power) {
                tracing::warn!(error = %err, "wallpaper: display notification cleanup failed");
            }
            if let Err(err) = WTSUnRegisterSessionNotification(window) {
                tracing::warn!(error = %err, "wallpaper: session notification cleanup failed");
            }
            let _ = RemoveWindowSubclass(window, Some(watch), SUBCLASS_ID);
        }
    }

    fn find_parent(&self) -> Result<DesktopParent> {
        unsafe {
            let progman = FindWindowW(w!("Progman"), PCWSTR::null())?;
            // Bounds the call even when Explorer is hung or restarting.
            let _ = SendMessageTimeoutW(
                progman,
                0x052C,
                WPARAM(0xD),
                LPARAM(1),
                SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                200,
                None,
            );
            if let Ok(icons) =
                FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null())
            {
                return Ok(DesktopParent {
                    window: progman.0 as usize,
                    icons: Some(icons.0 as usize),
                });
            }
            let mut owner = None;
            while let Ok(worker) = FindWindowExW(None, owner, w!("WorkerW"), PCWSTR::null()) {
                if FindWindowExW(Some(worker), None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok()
                {
                    let sibling = FindWindowExW(None, Some(worker), w!("WorkerW"), PCWSTR::null())?;
                    return Ok(DesktopParent {
                        window: sibling.0 as usize,
                        icons: None,
                    });
                }
                owner = Some(worker);
            }
            Err(Error::new(
                windows::core::HRESULT::from_win32(ERROR_NOT_FOUND.0),
                "Explorer wallpaper layer not found",
            ))
        }
    }

    fn alive(&self, window: HWND, parent: Option<DesktopParent>) -> bool {
        unsafe {
            IsWindow(Some(window)).as_bool()
                && parent.is_none_or(|parent| {
                    IsWindow(Some(hwnd(parent.window))).as_bool()
                        && GetAncestor(window, GA_PARENT) == hwnd(parent.window)
                        && parent
                            .icons
                            .is_none_or(|icons| IsWindow(Some(hwnd(icons))).as_bool())
                })
        }
    }

    fn place(&self, window: HWND, parent: DesktopParent, bounds: Rect) -> Result<()> {
        unsafe {
            SetWindowSubclass(window, Some(watch), SUBCLASS_ID, 0).ok()?;
            let parent_window = hwnd(parent.window);
            let mut origin = POINT {
                x: bounds.x,
                y: bounds.y,
            };
            ScreenToClient(parent_window, &mut origin).ok()?;
            let style = GetWindowLongPtrW(window, GWL_STYLE);
            let frame = WS_POPUP.0 | WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0;
            let child = (style & !(frame as isize)) | (WS_CHILD.0 | WS_DISABLED.0) as isize;
            set_style(window, GWL_STYLE, child)?;
            let extended = GetWindowLongPtrW(window, GWL_EXSTYLE);
            let extended = (extended & !(WS_EX_APPWINDOW.0 as isize))
                | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0) as isize;
            set_style(window, GWL_EXSTYLE, extended)?;
            if GetAncestor(window, GA_PARENT) != parent_window {
                // A NULL previous parent on first attachment is a valid result.
                SetLastError(ERROR_SUCCESS);
                let parent_result = SetParent(window, Some(parent_window));
                if GetAncestor(window, GA_PARENT) != parent_window {
                    parent_result?;
                    return Err(Error::new(
                        windows::core::HRESULT::from_win32(ERROR_NOT_FOUND.0),
                        "Explorer did not accept the wallpaper window",
                    ));
                }
            }
            SetWindowPos(
                window,
                Some(parent.icons.map_or(HWND_TOP, hwnd)),
                origin.x,
                origin.y,
                bounds.w,
                bounds.h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
            )
        }
    }

    fn monitors(&self) -> Result<Vec<Rect>> {
        let mut monitors = Vec::new();
        unsafe {
            EnumDisplayMonitors(
                None,
                None,
                Some(collect_monitor),
                LPARAM((&raw mut monitors) as isize),
            )
            .ok()?;
        }
        monitors.sort_by_key(|rect: &Rect| (rect.x, rect.y, rect.w, rect.h));
        Ok(monitors)
    }

    fn generations(&self) -> (u32, u32) {
        (
            DISPLAY_GENERATION.load(Relaxed),
            SHELL_GENERATION.load(Relaxed),
        )
    }

    fn dpi(&self, window: HWND) -> u32 {
        unsafe { GetDpiForWindow(window) }
    }

    fn pause_signals(&self) -> PauseSignals {
        let mut status = SYSTEM_POWER_STATUS::default();
        PauseSignals {
            locked: LOCKED.load(Relaxed),
            screen_off: DISPLAY_OFF.load(Relaxed),
            battery: unsafe { GetSystemPowerStatus(&mut status).is_ok() }
                && status.ACLineStatus == 0,
        }
    }

    fn covered(&self, spanning: bool) -> Vec<bool> {
        let Ok(monitors) = self.monitors() else {
            return Vec::new();
        };
        // SAFETY: plain queries; a null or stale window covers nothing.
        if spanning && unsafe { covered_monitor(GetForegroundWindow()) }.is_some() {
            return vec![true; monitors.len()];
        }
        let mut hidden: Vec<Rect> = Vec::new();
        // SAFETY: EnumWindows calls back synchronously with the pointer to `hidden`.
        if let Err(error) =
            unsafe { EnumWindows(Some(collect_covered), LPARAM((&raw mut hidden) as isize)) }
        {
            tracing::debug!(%error, "wallpaper: window list unavailable");
        }
        monitors.iter().map(|rect| hidden.contains(rect)).collect()
    }
}

fn hwnd(value: usize) -> HWND {
    HWND(value as *mut _)
}

unsafe fn set_style(window: HWND, index: WINDOW_LONG_PTR_INDEX, style: isize) -> Result<()> {
    unsafe {
        SetLastError(ERROR_SUCCESS);
        let old = SetWindowLongPtrW(window, index, style);
        if old == 0 && GetLastError() != ERROR_SUCCESS {
            return Err(Error::from_win32());
        }
    }
    Ok(())
}

unsafe fn session_locked() -> Result<bool> {
    let mut buffer = PWSTR::null();
    let mut bytes = 0;
    unsafe {
        // WTSSessionInfoEx (25) provides the current lock flag before the first event.
        WTSQuerySessionInformationW(
            None,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut bytes,
        )?;
        let locked = if !buffer.is_null() && bytes as usize >= size_of::<WTSINFOEXW>() {
            let info = &*buffer.0.cast::<WTSINFOEXW>();
            info.Level == 1
                && info.Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32
        } else {
            false
        };
        WTSFreeMemory(buffer.0.cast());
        Ok(locked)
    }
}

unsafe extern "system" fn watch(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match message {
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_DPICHANGED_AFTERPARENT | WM_SETTINGCHANGE => {
            DISPLAY_GENERATION.fetch_add(1, Relaxed);
        }
        WM_NCDESTROY => {
            let _ = unsafe { RemoveWindowSubclass(window, Some(watch), SUBCLASS_ID) };
        }
        WM_WTSSESSION_CHANGE => match wparam.0 as u32 {
            WTS_SESSION_LOCK => LOCKED.store(true, Relaxed),
            WTS_SESSION_UNLOCK => LOCKED.store(false, Relaxed),
            _ => {}
        },
        WM_POWERBROADCAST if wparam.0 == PBT_POWERSETTINGCHANGE as usize && lparam.0 != 0 => {
            // This pointer is valid for the duration of the registered power notification.
            let setting = unsafe { &*(lparam.0 as *const POWERBROADCAST_SETTING) };
            if setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE && setting.DataLength == 4 {
                DISPLAY_OFF.store(setting.Data[0] == 0, Relaxed);
            }
        }
        _ if message == TASKBAR_CREATED.load(Relaxed) => {
            SHELL_GENERATION.fetch_add(1, Relaxed);
        }
        _ => {}
    }
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

unsafe extern "system" fn collect_monitor(
    _: HMONITOR,
    _: HDC,
    rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    if let Some(rect) = unsafe { rect.as_ref() } {
        // EnumDisplayMonitors invokes the callback synchronously on this thread.
        unsafe { &mut *(data.0 as *mut Vec<Rect>) }.push((*rect).into());
    }
    BOOL(1)
}

unsafe extern "system" fn collect_covered(window: HWND, data: LPARAM) -> BOOL {
    if let Some(rect) = unsafe { covered_monitor(window) } {
        unsafe { &mut *(data.0 as *mut Vec<Rect>) }.push(rect);
    }
    BOOL(1)
}

/// Suspended Store apps and windows on another virtual desktop stay "visible"
/// but are cloaked by the compositor.
pub(super) unsafe fn cloaked(window: HWND) -> bool {
    let mut cloaked = 0_u32;
    // SAFETY: the attribute is one u32 and the buffer is that size.
    let known = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
    };
    known.is_ok() && cloaked != 0
}

/// The monitor this top-level window hides completely, if any: maximized over
/// the work area, or full screen. Overlays that only look full screen (click
/// through, layered, never focused) do not count unless they are in front.
unsafe fn covered_monitor(window: HWND) -> Option<Rect> {
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return None;
        }
        let foreground = window == GetForegroundWindow();
        let style = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        let has = |flags: WINDOW_EX_STYLE| (style & flags).0 != 0;
        if !foreground && has(WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW) {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut rect = RECT::default();
        if !GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONULL), &mut info).as_bool()
            || GetWindowRect(window, &mut rect).is_err()
        {
            return None;
        }
        let (screen, work) = (info.rcMonitor, info.rcWork);
        let contains = |inner: RECT| {
            rect.left <= inner.left
                && rect.top <= inner.top
                && rect.right >= inner.right
                && rect.bottom >= inner.bottom
        };
        let covers = contains(screen) && (foreground || !has(WS_EX_LAYERED | WS_EX_NOACTIVATE));
        let maximized = IsZoomed(window).as_bool() && contains(work);
        let shell_fullscreen = foreground
            && rect.right - rect.left >= screen.right - screen.left
            && rect.bottom - rect.top >= screen.bottom - screen.top
            && SHQueryUserNotificationState().is_ok_and(|state| {
                matches!(state, QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
            });
        if !(covers || maximized || shell_fullscreen) {
            return None;
        }
        if cloaked(window) {
            return None;
        }
        let mut class = [0u16; 32];
        let length = GetClassNameW(window, &mut class).max(0) as usize;
        let shell = matches!(
            String::from_utf16_lossy(&class[..length]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        );
        (!shell && window != GetShellWindow()).then(|| screen.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_desktop_offsets_include_monitors_left_and_above_primary() {
        let left = Rect {
            x: -1920,
            y: -180,
            w: 1920,
            h: 1080,
        };
        let primary = Rect {
            x: 0,
            y: 0,
            w: 2560,
            h: 1440,
        };
        let result = virtual_desktop(&[left, primary]);
        assert_eq!(
            result,
            Some((
                Rect {
                    x: -1920,
                    y: -180,
                    w: 4480,
                    h: 1620
                },
                vec![
                    Rect { x: 0, y: 0, ..left },
                    Rect {
                        x: 1920,
                        y: 180,
                        ..primary
                    }
                ],
            ))
        );
        assert_eq!(virtual_desktop(&[]), None);
    }

    #[test]
    fn placement_passes_physical_bounds_to_the_mock_platform() -> Result<()> {
        struct Mock {
            placed: std::sync::Mutex<Option<Rect>>,
        }

        impl WallpaperPlatform for Mock {
            fn subscribe(&self, _: HWND) -> Result<Notifications> {
                Ok(Notifications {
                    window: 0,
                    power: HPOWERNOTIFY::default(),
                })
            }

            fn unsubscribe(&self, _: Notifications) {}

            fn find_parent(&self) -> Result<DesktopParent> {
                Ok(DesktopParent {
                    window: 42,
                    icons: None,
                })
            }

            fn alive(&self, _: HWND, _: Option<DesktopParent>) -> bool {
                true
            }

            fn place(&self, _: HWND, _: DesktopParent, bounds: Rect) -> Result<()> {
                *self.placed.lock().expect("mock lock") = Some(bounds);
                Ok(())
            }

            fn monitors(&self) -> Result<Vec<Rect>> {
                Ok(vec![Rect {
                    x: -100,
                    y: 20,
                    w: 200,
                    h: 160,
                }])
            }

            fn generations(&self) -> (u32, u32) {
                (0, 0)
            }

            fn dpi(&self, _: HWND) -> u32 {
                96
            }

            fn pause_signals(&self) -> PauseSignals {
                PauseSignals::default()
            }

            fn covered(&self, _spanning: bool) -> Vec<bool> {
                vec![false]
            }
        }

        let platform = Mock {
            placed: std::sync::Mutex::new(None),
        };
        let offsets = place_virtual_desktop(&platform, HWND::default(), platform.find_parent()?)?;
        assert_eq!(
            offsets,
            vec![Rect {
                x: 0,
                y: 0,
                w: 200,
                h: 160
            }]
        );
        assert_eq!(
            *platform.placed.lock().expect("mock lock"),
            Some(Rect {
                x: -100,
                y: 20,
                w: 200,
                h: 160
            }),
        );
        Ok(())
    }

    #[test]
    fn any_active_pause_signal_pauses_and_battery_is_optional() {
        for bits in 0u8..8 {
            let signals = PauseSignals {
                locked: bits & 1 != 0,
                screen_off: bits & 2 != 0,
                battery: bits & 4 != 0,
            };
            assert_eq!(signals.should_pause(true), bits != 0);
            assert_eq!(signals.should_pause(false), bits & 3 != 0);
        }
    }
}
