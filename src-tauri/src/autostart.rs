//! "Start with Windows": one `HKCU\...\Run` value that launches WinKnife
//! hidden in the tray, so the wallpaper, taskbar style and tray shortcuts come
//! back after sign-in. Per-user, needs no admin, and removing the value undoes
//! it completely.

use crate::core::error::Result;
use crate::core::platform::{Hive, RegValue, Registry, REG_TYPE_SZ};

/// The flag the `Run` entry passes: start in the tray instead of on screen.
pub const BACKGROUND_FLAG: &str = "--background";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "WinKnife";

/// Whether this launch came from the `Run` entry.
pub fn is_background_launch(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().any(|arg| arg == BACKGROUND_FLAG)
}

fn command_line(exe: &str) -> String {
    format!("\"{exe}\" {BACKGROUND_FLAG}")
}

/// True when the `Run` value points at this exact executable.
pub fn enabled(registry: &dyn Registry, exe: &str) -> Result<bool> {
    let current = registry.value(Hive::CurrentUser, RUN_KEY, VALUE_NAME)?;
    Ok(current
        .and_then(|value| value.as_string())
        .is_some_and(|text| text.eq_ignore_ascii_case(&command_line(exe))))
}

/// Add or remove the `Run` value. Removing a value that is not there is fine.
pub fn set(registry: &dyn Registry, exe: &str, on: bool) -> Result<bool> {
    if on {
        let value = RegValue::string(VALUE_NAME, REG_TYPE_SZ, &command_line(exe));
        registry.set_value(Hive::CurrentUser, RUN_KEY, &value)?;
    } else if registry
        .value(Hive::CurrentUser, RUN_KEY, VALUE_NAME)?
        .is_some()
    {
        registry.delete_value(Hive::CurrentUser, RUN_KEY, VALUE_NAME)?;
    }
    enabled(registry, exe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::platform::MapRegistry;

    const EXE: &str = r"T:\Programlar\WinKnife\winknife.exe";

    #[test]
    fn turning_on_writes_a_quoted_background_launch_and_off_removes_it() {
        let registry = MapRegistry::new();
        assert!(!enabled(&registry, EXE).unwrap());
        assert!(set(&registry, EXE, true).unwrap());
        let written = registry
            .value(Hive::CurrentUser, RUN_KEY, VALUE_NAME)
            .unwrap()
            .unwrap();
        assert_eq!(
            written.as_string().unwrap(),
            format!("\"{EXE}\" --background")
        );
        assert!(!set(&registry, EXE, false).unwrap());
        assert!(registry
            .value(Hive::CurrentUser, RUN_KEY, VALUE_NAME)
            .unwrap()
            .is_none());
        assert!(!set(&registry, EXE, false).unwrap());
    }

    #[test]
    fn an_entry_for_another_copy_does_not_count_as_on() {
        let registry = MapRegistry::new();
        set(&registry, r"C:\old\winknife.exe", true).unwrap();
        assert!(!enabled(&registry, EXE).unwrap());
    }

    #[test]
    fn only_the_exact_flag_marks_a_background_launch() {
        assert!(is_background_launch([
            "winknife.exe".into(),
            "--background".into()
        ]));
        assert!(!is_background_launch([
            "winknife.exe".into(),
            "--module".into(),
            "background".into()
        ]));
    }
}
