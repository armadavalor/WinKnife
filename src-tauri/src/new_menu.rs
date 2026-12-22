//! "Sticky note" in the New menu of the desktop and of folders. Explorer lists
//! file types there; this one, `.winknife-note`, runs a command instead of
//! creating a file. Per-user, needs no admin, and turning it off removes every
//! value it wrote.

use crate::core::error::Result;
use crate::core::platform::{Hive, RegValue, Registry, REG_TYPE_SZ};

/// The flag the menu entry passes: only start a new note.
pub const NEW_NOTE_FLAG: &str = "--new-note";

const EXTENSION: &str = r"Software\Classes\.winknife-note";
const SHELL_NEW: &str = r"Software\Classes\.winknife-note\ShellNew";
const FILE_TYPE: &str = r"Software\Classes\WinKnife.Note";
const COMMAND: &str = "Command";

/// Key, value name and text of the entry. The command comes last: without it
/// Explorer ignores the rest.
fn entry(exe: &str, turkish: bool) -> [(&'static str, &'static str, String); 4] {
    let name = if turkish {
        "Yapışkan not"
    } else {
        "Sticky note"
    };
    [
        (FILE_TYPE, "", name.to_owned()),
        (EXTENSION, "", "WinKnife.Note".to_owned()),
        (SHELL_NEW, "IconPath", format!("{exe},0")),
        (SHELL_NEW, COMMAND, format!("\"{exe}\" {NEW_NOTE_FLAG}")),
    ]
}

/// True when the entry starts this exact executable.
pub fn enabled(registry: &dyn Registry, exe: &str) -> Result<bool> {
    let current = registry.value(Hive::CurrentUser, SHELL_NEW, COMMAND)?;
    let [.., (_, _, command)] = entry(exe, false);
    Ok(current
        .and_then(|value| value.as_string())
        .is_some_and(|text| text.eq_ignore_ascii_case(&command)))
}

/// Add or remove the entry, named in the interface language.
pub fn set(registry: &dyn Registry, exe: &str, on: bool, turkish: bool) -> Result<bool> {
    let entry = entry(exe, turkish);
    if on {
        for (key, name, text) in &entry {
            let value = RegValue::string(*name, REG_TYPE_SZ, text);
            registry.set_value(Hive::CurrentUser, key, &value)?;
        }
    } else {
        for (key, name, _) in entry.iter().rev() {
            if registry.value(Hive::CurrentUser, key, name)?.is_some() {
                registry.delete_value(Hive::CurrentUser, key, name)?;
            }
        }
    }
    enabled(registry, exe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::platform::MapRegistry;

    const EXE: &str = r"T:\Programs\WinKnife\winknife.exe";

    #[test]
    fn the_entry_starts_a_note_and_leaves_nothing_behind_when_turned_off() {
        let registry = MapRegistry::new();
        assert!(!enabled(&registry, EXE).unwrap());
        assert!(set(&registry, EXE, true, true).unwrap());
        assert!(!enabled(&registry, r"C:\old\winknife.exe").unwrap());
        let text = |key, name| {
            let value = registry.value(Hive::CurrentUser, key, name).unwrap();
            value.and_then(|value| value.as_string())
        };
        assert_eq!(text(FILE_TYPE, "").as_deref(), Some("Yapışkan not"));
        assert_eq!(
            text(SHELL_NEW, COMMAND),
            Some(format!("\"{EXE}\" --new-note"))
        );
        assert!(!set(&registry, EXE, false, true).unwrap());
        for (key, name, _) in entry(EXE, true) {
            assert_eq!(text(key, name), None, "{key} {name}");
        }
        assert!(!set(&registry, EXE, false, true).unwrap());
    }
}
