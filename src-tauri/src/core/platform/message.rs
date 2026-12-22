//! A native error box for a start that cannot go on.
//!
//! The release build has no console (`windows_subsystem = "windows"`), so an
//! error out of Tauri's `setup` used to end the process with nothing on
//! screen. The one case worth a box is a database written by a newer build
//! (round 3): the user has to be told to install that version again rather
//! than see the app vanish.
//!
//! A modal box blocks until it is dismissed, so it is gated on
//! [`real_os_effects_armed`](super::real_os_effects_armed) like everything else
//! here that reaches the desktop: a test can never open one.

/// Show `text` in a modal error box titled `title`. Returns whether a box
/// was shown; a build that may not reach the OS shows nothing.
pub fn show_fatal_error(title: &str, text: &str) -> bool {
    if !super::real_os_effects_armed() {
        return false;
    }
    show(title, text)
}

#[cfg(windows)]
fn show(title: &str, text: &str) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND,
    };

    // SAFETY: both strings are owned, NUL-terminated wide strings that outlive
    // the call, and no owner window is passed.
    let pressed = unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        )
    };
    pressed.0 != 0
}

#[cfg(not(windows))]
fn show(_title: &str, _text: &str) -> bool {
    false
}

/// Ask a yes/no question that answers itself with No after `seconds`, for a
/// change the user may not be able to see (a screen that stayed dark). Blocks
/// the calling thread, which must not be the UI thread. An unarmed build shows
/// nothing and answers No.
pub(crate) fn confirm_within(title: &str, text: &str, seconds: u32) -> bool {
    super::real_os_effects_armed() && ask(title, text, seconds)
}

#[cfg(windows)]
fn ask(title: &str, text: &str, seconds: u32) -> bool {
    use windows::core::{BOOL, HSTRING};
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EndDialog, EnumThreadWindows, KillTimer, MessageBoxW, SetTimer, IDNO, IDYES, MB_DEFBUTTON2,
        MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO,
    };

    unsafe extern "system" fn close(window: HWND, _: LPARAM) -> BOOL {
        // Fails harmlessly on this thread's non-dialog helper windows.
        let _ = unsafe { EndDialog(window, IDNO.0 as isize) };
        BOOL(1)
    }
    unsafe extern "system" fn expire(_: HWND, _: u32, timer: usize, _: u32) {
        unsafe {
            let _ = KillTimer(None, timer);
            let _ = EnumThreadWindows(GetCurrentThreadId(), Some(close), LPARAM(0));
        }
    }

    // SAFETY: the timer belongs to this thread and fires inside the message
    // box's own loop; the strings outlive the call.
    unsafe {
        let timer = SetTimer(None, 0, seconds.saturating_mul(1000), Some(expire));
        if timer == 0 {
            return false;
        }
        let answer = MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND,
        );
        let _ = KillTimer(None, timer);
        answer == IDYES
    }
}

#[cfg(not(windows))]
fn ask(_title: &str, _text: &str, _seconds: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test build is never armed, so it can never block on a modal box.
    #[test]
    fn a_test_build_never_shows_a_box() {
        assert!(!show_fatal_error("WinKnife", "a test"));
    }
}
