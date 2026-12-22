//! What closing the main window does while something still runs from the
//! tray (live wallpaper, taskbar style, start with Windows).

use serde::{Deserialize, Serialize};

use crate::core::db::Database;
use crate::core::error::Result;
use crate::core::settings;

const KEY: &str = "window-close";

/// Event sent to the main window when it should ask what closing means.
pub const ASK_EVENT: &str = "window:close-requested";

/// The user's standing answer to "Keep WinKnife running in the tray?".
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CloseBehavior {
    #[default]
    Ask,
    Tray,
    Quit,
}

/// What one close request turns into.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseAction {
    /// Nothing keeps running, or the user chose to quit: end the app.
    Quit,
    /// Close the window (its WebView2 goes with it) and keep running from
    /// the tray; the tray or a second launch builds it again.
    Tray,
    /// Keep the window and ask the user.
    Ask,
}

/// Decide a close request. Nothing to keep alive means quitting without asking.
#[must_use]
pub fn decide(behavior: CloseBehavior, keeps_running: bool) -> CloseAction {
    match (keeps_running, behavior) {
        (false, _) | (true, CloseBehavior::Quit) => CloseAction::Quit,
        (true, CloseBehavior::Tray) => CloseAction::Tray,
        (true, CloseBehavior::Ask) => CloseAction::Ask,
    }
}

/// The saved choice; nothing saved means ask.
///
/// # Errors
/// Returns an error when settings storage cannot be read.
pub fn load(db: &Database) -> Result<CloseBehavior> {
    db.with(|conn| Ok(settings::get_module(conn, KEY)?.unwrap_or_default()))
}

/// Remember the choice.
///
/// # Errors
/// Returns an error when settings storage cannot be written.
pub fn save(db: &Database, behavior: CloseBehavior) -> Result<CloseBehavior> {
    db.with(|conn| settings::set_module(conn, KEY, &behavior))?;
    Ok(behavior)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_running_quits_without_asking() {
        for behavior in [CloseBehavior::Ask, CloseBehavior::Tray, CloseBehavior::Quit] {
            assert_eq!(decide(behavior, false), CloseAction::Quit);
        }
    }

    #[test]
    fn a_running_feature_follows_the_saved_choice() {
        assert_eq!(decide(CloseBehavior::Ask, true), CloseAction::Ask);
        assert_eq!(decide(CloseBehavior::Tray, true), CloseAction::Tray);
        assert_eq!(decide(CloseBehavior::Quit, true), CloseAction::Quit);
    }

    #[test]
    fn the_choice_defaults_to_ask_and_persists() -> Result<()> {
        let db = Database::new(crate::core::db::open_in_memory()?);
        assert_eq!(load(&db)?, CloseBehavior::Ask);
        save(&db, CloseBehavior::Tray)?;
        assert_eq!(load(&db)?, CloseBehavior::Tray);
        Ok(())
    }
}
