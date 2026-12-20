//! Taskbar composition and desktop window discovery behind a mockable boundary.

use serde::{Deserialize, Serialize};

/// Availability of the taskbar composition API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskbarSupport {
    Unsupported,
    Supported,
    Limited,
}

/// Native WCA_ACCENT_POLICY payload.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AccentPolicy {
    pub state: i32,
    pub flags: u32,
    pub gradient_color: u32,
    pub animation_id: u32,
}

/// Desktop state and taskbar operations used by the worker.
pub(crate) trait TaskbarPlatform: Send + Sync {
    fn support(&self) -> TaskbarSupport;
    fn watch(&self, refresh: &mut dyn FnMut() -> bool);
    fn has_maximized_window(&self) -> bool;
    fn apply(&self, policy: AccentPolicy) -> bool;
    fn restore(&self);
}

/// No desktop effects in dry runs, tests and on unsupported platforms.
pub(crate) struct UnsupportedTaskbar;

impl TaskbarPlatform for UnsupportedTaskbar {
    fn support(&self) -> TaskbarSupport {
        TaskbarSupport::Unsupported
    }

    fn watch(&self, _: &mut dyn FnMut() -> bool) {}
    fn has_maximized_window(&self) -> bool {
        false
    }
    fn apply(&self, _: AccentPolicy) -> bool {
        false
    }
    fn restore(&self) {}
}

#[cfg(windows)]
pub(crate) use windows_backend::WindowsTaskbar;

#[cfg(windows)]
mod windows_backend {
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::mem::{size_of, transmute};
    use std::time::{Duration, Instant};

    use windows::core::{s, w, BOOL, PCWSTR};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WAIT_FAILED, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows,
        GetClassNameW, GetWindow, GetWindowLongW, IsIconic, IsWindowVisible, IsZoomed,
        MsgWaitForMultipleObjects, PeekMessageW, RegisterClassW, RegisterWindowMessageW,
        SendNotifyMessageW, UnregisterClassW, EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE, GW_OWNER, MSG,
        PM_REMOVE, QS_ALLINPUT, WINDOW_EX_STYLE, WINDOW_STYLE, WINEVENT_OUTOFCONTEXT,
        WM_DISPLAYCHANGE, WM_DWMCOLORIZATIONCOLORCHANGED, WM_SETTINGCHANGE, WM_THEMECHANGED,
        WNDCLASSW, WS_EX_TOOLWINDOW,
    };

    use super::{AccentPolicy, TaskbarPlatform, TaskbarSupport};

    const WCA_ACCENT_POLICY: i32 = 19;
    const POLL_INTERVAL: Duration = Duration::from_millis(500);
    const WINDOW_CLASS: PCWSTR = w!("WinKnife.TaskbarStyle.Events");

    thread_local! {
        static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
        static REFRESH: Cell<bool> = const { Cell::new(false) };
    }

    #[repr(C)]
    struct CompositionData {
        attribute: i32,
        data: *mut c_void,
        size: usize,
    }

    type SetComposition = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

    pub(crate) struct WindowsTaskbar {
        set: SetComposition,
        support: TaskbarSupport,
    }

    impl WindowsTaskbar {
        pub(crate) fn new() -> Option<Self> {
            // SAFETY: user32 is already loaded in the desktop process and the
            // export, if present, has the SetComposition ABI above.
            let set = unsafe {
                let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
                let export = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
                transmute::<unsafe extern "system" fn() -> isize, SetComposition>(export)
            };
            let support = if build_number().is_some_and(|build| build >= 22621) {
                TaskbarSupport::Limited
            } else {
                TaskbarSupport::Supported
            };
            Some(Self { set, support })
        }

        fn set_policy(&self, hwnd: HWND, mut policy: AccentPolicy) -> bool {
            let mut data = CompositionData {
                attribute: WCA_ACCENT_POLICY,
                data: (&mut policy as *mut AccentPolicy).cast(),
                size: size_of::<AccentPolicy>(),
            };
            // SAFETY: the payload and data are valid for the synchronous call.
            unsafe { (self.set)(hwnd, &mut data).as_bool() }
        }
    }

    impl TaskbarPlatform for WindowsTaskbar {
        fn support(&self) -> TaskbarSupport {
            self.support
        }

        fn watch(&self, refresh: &mut dyn FnMut() -> bool) {
            // SAFETY: window and out-of-context hook are created, pumped and
            // released on this worker. The callbacks use only thread locals.
            unsafe {
                let instance = GetModuleHandleW(PCWSTR::null())
                    .ok()
                    .map(|h| HINSTANCE(h.0));
                TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
                let atom = RegisterClassW(&WNDCLASSW {
                    hInstance: instance.unwrap_or_default(),
                    lpszClassName: WINDOW_CLASS,
                    lpfnWndProc: Some(window_proc),
                    ..Default::default()
                });
                let window = if atom != 0 {
                    CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        WINDOW_CLASS,
                        PCWSTR::null(),
                        WINDOW_STYLE(0),
                        0,
                        0,
                        0,
                        0,
                        None,
                        None,
                        instance,
                        None,
                    )
                    .ok()
                } else {
                    None
                };
                let hook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    None,
                    Some(foreground_changed),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                );
                let mut deadline = Instant::now();
                loop {
                    let mut message = MSG::default();
                    // Bound the queue drain so a stream of input cannot delay
                    // the fallback deadline or a requested shutdown.
                    for _ in 0..64 {
                        if !PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                            break;
                        }
                        DispatchMessageW(&message);
                    }
                    let notified = REFRESH.replace(false);
                    let now = Instant::now();
                    if notified || now >= deadline {
                        if !refresh() {
                            break;
                        }
                        deadline = Instant::now() + POLL_INTERVAL;
                    }
                    let wait = deadline.saturating_duration_since(Instant::now());
                    let millis = wait.as_millis() as u32 + 1;
                    if MsgWaitForMultipleObjects(None, false, millis, QS_ALLINPUT) == WAIT_FAILED {
                        std::thread::sleep(wait);
                    }
                }
                if !hook.is_invalid() {
                    let _ = UnhookWinEvent(hook);
                }
                if let Some(hwnd) = window {
                    let _ = DestroyWindow(hwnd);
                }
                if atom != 0 {
                    let _ = UnregisterClassW(WINDOW_CLASS, instance);
                }
            }
        }

        fn has_maximized_window(&self) -> bool {
            unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
                // SAFETY: EnumWindows passes our live bool and the current HWND.
                unsafe {
                    if !IsWindowVisible(hwnd).as_bool()
                        || IsIconic(hwnd).as_bool()
                        || !IsZoomed(hwnd).as_bool()
                        || GetWindow(hwnd, GW_OWNER).is_ok()
                        || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
                    {
                        return true.into();
                    }
                    let mut cloaked = 0u32;
                    let _ = DwmGetWindowAttribute(
                        hwnd,
                        DWMWA_CLOAKED,
                        (&mut cloaked as *mut u32).cast(),
                        size_of::<u32>() as u32,
                    );
                    if cloaked == 0 {
                        *(data.0 as *mut bool) = true;
                        return false.into();
                    }
                }
                true.into()
            }
            let mut found = false;
            // SAFETY: enumeration is synchronous and the callback does not retain the pointer.
            let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut found as *mut bool as isize)) };
            found
        }

        fn apply(&self, policy: AccentPolicy) -> bool {
            let mut success = true;
            for hwnd in taskbars() {
                success &= self.set_policy(hwnd, policy);
            }
            success
        }

        fn restore(&self) {
            for hwnd in taskbars() {
                let disabled = self.set_policy(hwnd, AccentPolicy::default());
                // SAFETY: system message with no borrowed payload. Explorer
                // re-reads its theme on its own thread without blocking exit.
                let theme =
                    unsafe { SendNotifyMessageW(hwnd, WM_THEMECHANGED, WPARAM(0), LPARAM(0)) };
                if !disabled || theme.is_err() {
                    tracing::debug!("taskbar style: Explorer did not accept the restore request");
                }
            }
        }
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if matches!(
            message,
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED
        ) || (message != 0 && message == TASKBAR_CREATED.get())
        {
            REFRESH.set(true);
        }
        // SAFETY: forward the current message and its original arguments.
        unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
    }

    unsafe extern "system" fn foreground_changed(
        _: HWINEVENTHOOK,
        _: u32,
        _: HWND,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        REFRESH.set(true);
    }

    fn taskbars() -> Vec<HWND> {
        unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
            let mut name = [0u16; 32];
            // SAFETY: GetClassNameW writes to the supplied slice, and data
            // points to the live Vec passed to synchronous EnumWindows.
            unsafe {
                let len = GetClassNameW(hwnd, &mut name) as usize;
                if &name[..len] == w!("Shell_TrayWnd").as_wide()
                    || &name[..len] == w!("Shell_SecondaryTrayWnd").as_wide()
                {
                    (*(data.0 as *mut Vec<HWND>)).push(hwnd);
                }
            }
            true.into()
        }

        let mut bars = Vec::new();
        // SAFETY: enumeration is synchronous and the callback does not retain the pointer.
        let _ = unsafe { EnumWindows(Some(visit), LPARAM(&mut bars as *mut Vec<HWND> as isize)) };
        bars
    }

    fn build_number() -> Option<u32> {
        #[repr(C)]
        struct VersionInfo {
            size: u32,
            major: u32,
            minor: u32,
            build: u32,
            platform: u32,
            service_pack: [u16; 128],
        }

        type GetVersion = unsafe extern "system" fn(*mut VersionInfo) -> i32;
        let mut info = VersionInfo {
            size: size_of::<VersionInfo>() as u32,
            major: 0,
            minor: 0,
            build: 0,
            platform: 0,
            service_pack: [0; 128],
        };
        // SAFETY: ntdll is already loaded. RtlGetVersion accepts a writable
        // RTL_OSVERSIONINFOW initialized with its size.
        unsafe {
            let ntdll = GetModuleHandleW(w!("ntdll.dll")).ok()?;
            let export = GetProcAddress(ntdll, s!("RtlGetVersion"))?;
            let get_version = transmute::<unsafe extern "system" fn() -> isize, GetVersion>(export);
            (get_version(&mut info) == 0).then_some(info.build)
        }
    }
}
