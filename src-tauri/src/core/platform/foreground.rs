//! Which app is in front, and quiet window moves that never steal its focus.

/// Names compare without `.exe` and case, the way people write them.
pub(crate) fn app_name(path: &std::path::Path) -> Option<String> {
    Some(path.file_stem()?.to_string_lossy().to_lowercase())
}

pub(crate) use sys::{front_app, is_front, open_apps, raise, send_to_back, set_visible};

mod sys {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsWindowVisible, SetWindowPos, ShowWindow, GWL_EXSTYLE, GW_OWNER,
        HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE,
        SW_SHOWNOACTIVATE, WS_EX_TOOLWINDOW,
    };

    use super::app_name;

    /// The desktop itself, and the frame every Store app shares.
    const UNNAMEABLE: [&str; 2] = ["explorer", "applicationframehost"];

    fn owner(window: HWND) -> Option<String> {
        let mut pid = 0;
        // SAFETY: plain query; a window that is gone leaves `pid` at 0.
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        if pid == std::process::id() {
            return None;
        }
        app_name(&crate::core::platform::network::exe_path(pid)?)
    }

    /// The app whose window has the focus; `None` when that is WinKnife itself
    /// or cannot be told, which callers treat as "nothing changed".
    pub(crate) fn front_app() -> Option<String> {
        // SAFETY: no arguments; a null window has no owner.
        owner(unsafe { GetForegroundWindow() })
    }

    pub(crate) fn is_front(window: HWND) -> bool {
        // SAFETY: no arguments, only compared.
        window == unsafe { GetForegroundWindow() }
    }

    /// Apps with a window on the taskbar, the most recently used first.
    pub(crate) fn open_apps() -> Vec<String> {
        unsafe extern "system" fn collect(window: HWND, data: LPARAM) -> BOOL {
            // SAFETY: plain queries; a stale handle fails each of them.
            let listed = unsafe {
                IsWindowVisible(window).as_bool()
                    && GetWindow(window, GW_OWNER).is_err()
                    && GetWindowTextLengthW(window) > 0
                    && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0
                    && !crate::core::platform::wallpaper::cloaked(window)
            };
            if listed {
                // SAFETY: the pointer handed to EnumWindows below.
                let apps = unsafe { &mut *(data.0 as *mut Vec<String>) };
                if let Some(name) = owner(window) {
                    if !apps.contains(&name) && !UNNAMEABLE.contains(&name.as_str()) {
                        apps.push(name);
                    }
                }
            }
            BOOL(1)
        }
        let mut apps: Vec<String> = Vec::new();
        // SAFETY: EnumWindows calls back synchronously with the pointer to `apps`.
        if let Err(error) = unsafe { EnumWindows(Some(collect), LPARAM((&raw mut apps) as isize)) }
        {
            tracing::debug!(%error, "window list unavailable");
        }
        apps
    }

    /// Show or hide without taking the focus from the app in front.
    pub(crate) fn set_visible(window: HWND, visible: bool) {
        // SAFETY: plain calls on a window handle; a stale one is refused.
        unsafe {
            if IsWindowVisible(window).as_bool() != visible {
                let _ = ShowWindow(window, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }

    fn reorder(window: HWND, after: HWND) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: only the stacking order changes.
        if let Err(error) = unsafe { SetWindowPos(window, Some(after), 0, 0, 0, 0, flags) } {
            tracing::debug!(%error, "window order was not changed");
        }
    }

    /// Bring a window above the others; `stay` keeps it there.
    pub(crate) fn raise(window: HWND, stay: bool) {
        reorder(window, HWND_TOPMOST);
        if !stay {
            reorder(window, HWND_NOTOPMOST);
        }
    }

    /// Put a window behind all others, on the desktop.
    pub(crate) fn send_to_back(window: HWND) {
        reorder(window, HWND_BOTTOM);
    }
}

#[cfg(test)]
mod tests {
    use super::app_name;
    use std::path::Path;

    #[test]
    fn an_app_is_its_file_name_without_case_or_extension() {
        assert_eq!(
            app_name(Path::new(r"C:\Program Files\Adobe\Photoshop.EXE")).as_deref(),
            Some("photoshop")
        );
    }
}
