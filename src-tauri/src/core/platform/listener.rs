//! A hidden top-level window that lives as long as the app.
//!
//! Why: display, session and power notifications are delivered to a window,
//! and the main window is destroyed whenever WinKnife sits in the tray (its
//! WebView2 alone holds hundreds of megabytes). Broadcasts such as
//! `WM_DISPLAYCHANGE` and `TaskbarCreated` only reach top-level windows, so
//! this is a plain hidden one, not a message-only window.

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, RegisterClassW, WINDOW_STYLE, WNDCLASSW, WS_EX_TOOLWINDOW,
};

const WINDOW_CLASS: PCWSTR = w!("WinKnife.Listener");

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: forwards the current message with its original arguments.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Create the listener on the calling thread, which must pump messages for the
/// app's lifetime (the Tauri main thread does).
///
/// # Errors
/// Returns the Win32 error when the window cannot be created.
pub(crate) fn create() -> windows::core::Result<HWND> {
    // SAFETY: plain Win32 calls with static class data; the window proc only
    // forwards to `DefWindowProcW`, and callers subclass the window.
    unsafe {
        let instance = GetModuleHandleW(None).ok().map(|h| HINSTANCE(h.0));
        // A second registration fails harmlessly; the class is the same.
        RegisterClassW(&WNDCLASSW {
            hInstance: instance.unwrap_or_default(),
            lpszClassName: WINDOW_CLASS,
            lpfnWndProc: Some(window_proc),
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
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
    }
}
