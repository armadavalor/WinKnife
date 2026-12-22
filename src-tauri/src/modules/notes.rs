//! Sticky notes: small windows with text, checklists, sums and reminders.
//!
//! Each note is one settings row (`note.<id>`), so a damaged row costs one
//! note and a new field needs no migration. Edits land in memory and reach the
//! database once a second; closing a note keeps it in the list, deleting moves
//! it to the trash, and only the trash can remove it for good.

pub(crate) mod window;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use crate::core::db::Database;
use crate::core::error::Result;
use crate::core::module::{ModuleCapabilities, ModuleCategory, ModuleManifest, ToolModule};
use crate::core::settings;

const KEY_PREFIX: &str = "note.";
const IMAGE_PREFIX: &str = "note-image.";
/// Characters of base64; the page scales pictures to far less.
const MAX_IMAGE: usize = 8 * 1024 * 1024;
/// About 20 pages; a note is not a document. Mirrored in `note-editor.ts`.
const MAX_TEXT_CHARS: usize = 60_000;
const MAX_NOTES: usize = 500;
const MAX_MARKS: usize = 10_000;

/// Sidebar entry for sticky notes.
#[derive(Default)]
pub struct NotesModule;

impl ToolModule for NotesModule {
    fn id(&self) -> &'static str {
        "notes"
    }

    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "notes".into(),
            name: "Sticky notes".into(),
            description: "Notes on the desktop with checklists, sums and reminders.".into(),
            icon: "note".into(),
            category: ModuleCategory::System,
            capabilities: ModuleCapabilities::NONE,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Paper {
    #[default]
    Straw,
    Shell,
    Sage,
    Sky,
    Lilac,
    Ink,
}

/// Where a note sits among other windows.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Layer {
    #[default]
    Normal,
    /// Above everything.
    Top,
    /// Behind everything, on the desktop.
    Desktop,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum MarkKind {
    Bold,
    Heading,
    Ink,
    Highlight,
    Spacing,
}

/// Formatting of a part of the text, which itself stays plain. Only the note's
/// page reads the positions; they count UTF-16 units.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Mark {
    from: u32,
    to: u32,
    kind: MarkKind,
    /// A name that ends up in a CSS class, such as a colour.
    value: String,
}

impl Mark {
    fn is_valid(&self) -> bool {
        self.from < self.to
            && (1..=16).contains(&self.value.len())
            && self.value.bytes().all(|b| b.is_ascii_lowercase())
    }
}

/// The part a note's own window edits. Times are Unix milliseconds.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Content {
    pub(crate) text: String,
    marks: Vec<Mark>,
    pub(crate) paper: Paper,
    pub(crate) layer: Layer,
    /// Rolled up to its title.
    pub(crate) folded: bool,
    pub(crate) remind_at: Option<i64>,
    /// The reminder went off and nobody has answered it yet.
    pub(crate) due: bool,
    /// Show the note only while this app is in front (see `front_app`).
    pub(crate) app: Option<String>,
}

/// How a note looks, set in its settings window.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Style {
    /// Font family; empty for the default.
    font: String,
    /// CSS pixels.
    font_size: u32,
    /// Percent of the font size.
    line_spacing: u32,
    /// Of the background, in percent; the text always stays solid.
    opacity: u32,
    /// `#rrggbb` instead of the paper's colour.
    color: Option<String>,
    /// `#rrggbb` for the text instead of the colour that suits the background.
    ink: Option<String>,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            font: String::new(),
            font_size: 15,
            line_spacing: 145,
            opacity: 100,
            color: None,
            ink: None,
        }
    }
}

impl Style {
    /// Whether the desktop shows through.
    fn is_sheer(&self) -> bool {
        self.opacity < 100
    }

    /// Within limits that keep a note readable, or at least findable.
    fn is_valid(&self) -> bool {
        let hex = |color: &String| {
            color.strip_prefix('#').is_some_and(|digits| {
                digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit())
            })
        };
        let odd = |c: char| c.is_control() || matches!(c, '"' | '\\');
        self.font.chars().count() <= 64
            && !self.font.contains(odd)
            && (8..=72).contains(&self.font_size)
            && (100..=250).contains(&self.line_spacing)
            && (10..=100).contains(&self.opacity)
            && self.color.iter().chain(&self.ink).all(hex)
    }
}

/// A note as stored and as the interface sees it.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Note {
    pub(crate) id: String,
    #[serde(flatten)]
    pub(crate) content: Content,
    style: Style,
    /// When the background picture was set; the picture has its own row.
    image: Option<i64>,
    /// Whether its window is on the desktop.
    pub(crate) open: bool,
    pub(crate) trashed_at: Option<i64>,
    updated_at: i64,
    /// Whether it ever held text.
    written: bool,
    /// Screen pixels.
    pub(crate) position: Option<(i32, i32)>,
    /// Unscaled size of the unfolded window.
    pub(crate) size: Option<(u32, u32)>,
}

impl Note {
    /// The first line with something in it, without its checkbox.
    pub(crate) fn title(&self) -> &str {
        self.content
            .text
            .lines()
            .map(|line| line.trim_start_matches(['☐', '☑']).trim())
            .find(|line| !line.is_empty())
            .unwrap_or_default()
    }

    /// Whether the note belongs on screen while `front` has the focus; `None`
    /// for a note that is not tied to an app. A due reminder always shows.
    pub(crate) fn visible_with(&self, front: &str) -> Option<bool> {
        let app = self.content.app.as_ref()?;
        Some(self.content.due || app == front)
    }
}

#[derive(Default)]
struct State {
    notes: BTreeMap<String, Note>,
    /// Notes whose window was asked to save and close.
    closing: BTreeSet<String>,
    /// Ids whose row is behind memory; one that is gone from `notes` is deleted.
    dirty: BTreeSet<String>,
}

/// All notes, in memory and on their way to the database.
#[derive(Default)]
pub struct NotesService {
    state: Mutex<State>,
    /// Held from snapshot to written, so an older snapshot never lands last.
    writing: Mutex<()>,
}

impl NotesService {
    /// Load every note. A row that cannot be read is left alone and skipped.
    pub(crate) fn load(db: &Database) -> Self {
        let rows = db.with(|conn| {
            let mut query =
                conn.prepare("SELECT key, value FROM settings WHERE key LIKE 'note.%'")?;
            let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok(rows.collect::<std::result::Result<Vec<(String, String)>, _>>()?)
        });
        let rows = rows.unwrap_or_else(|error| {
            tracing::warn!(%error, "the sticky notes could not be loaded");
            Vec::new()
        });
        let mut state = State::default();
        for (key, value) in rows {
            let id = key.trim_start_matches(KEY_PREFIX).to_owned();
            match serde_json::from_str::<Note>(&value) {
                Ok(note) => {
                    state.notes.insert(id.clone(), Note { id, ..note });
                }
                Err(error) => tracing::warn!(%error, note = %id, "skipping an unreadable note"),
            }
        }
        Self {
            state: Mutex::new(state),
            writing: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Change one note and queue it for saving. `false` when it does not exist.
    fn change(&self, id: &str, change: impl FnOnce(&mut Note)) -> bool {
        let mut state = self.state();
        let Some(note) = state.notes.get_mut(id) else {
            return false;
        };
        change(note);
        state.dirty.insert(id.to_owned());
        true
    }

    /// Every note, the last edited first.
    pub(crate) fn list(&self) -> Vec<Note> {
        let mut notes: Vec<Note> = self.state().notes.values().cloned().collect();
        notes.sort_by_key(|note| std::cmp::Reverse(note.updated_at));
        notes
    }

    pub(crate) fn get(&self, id: &str) -> Option<Note> {
        self.state().notes.get(id).cloned()
    }

    /// Notes with a window, now or at the next start.
    pub(crate) fn open_notes(&self) -> Vec<Note> {
        let state = self.state();
        state.notes.values().filter(|n| n.open).cloned().collect()
    }

    /// Whether quitting would take something from the user: a note on screen
    /// or a reminder that would not go off.
    pub(crate) fn needs_the_app(&self) -> bool {
        self.state()
            .notes
            .values()
            .any(|note| note.open || note.content.remind_at.is_some())
    }

    /// Start an empty note that looks like the one used last. `None` when the list is full.
    pub(crate) fn create(&self, now: i64) -> Option<Note> {
        let mut state = self.state();
        if state.notes.len() >= MAX_NOTES {
            return None;
        }
        let last = state.notes.values().max_by_key(|note| note.updated_at);
        let (paper, style) = last
            .map(|note| (note.content.paper, note.style.clone()))
            .unwrap_or_default();
        let note = Note {
            id: uuid::Uuid::new_v4().to_string(),
            content: Content {
                paper,
                ..Content::default()
            },
            style,
            open: true,
            updated_at: now,
            ..Note::default()
        };
        state.dirty.insert(note.id.clone());
        state.notes.insert(note.id.clone(), note.clone());
        Some(note)
    }

    /// Take over what the note's window shows. `false` when it is out of bounds
    /// or the note is gone. The window can be a moment behind: a reminder time that
    /// has passed was sent before [`Self::ring`] and must not bring it back.
    pub(crate) fn edit(&self, id: &str, content: Content, now: i64) -> bool {
        if content.text.chars().count() > MAX_TEXT_CHARS
            || content.marks.len() > MAX_MARKS
            || !content.marks.iter().all(Mark::is_valid)
        {
            return false;
        }
        self.change(id, |note| {
            if note.content.text != content.text || note.content.marks != content.marks {
                note.updated_at = now;
            }
            note.written |= !content.text.trim().is_empty();
            let Content { remind_at, due, .. } = note.content;
            note.content = content;
            if note.trashed_at.is_some() || note.content.remind_at.is_some_and(|at| at <= now) {
                note.content.remind_at = remind_at;
                note.content.due = due;
            }
        })
    }

    /// `false` when the note is gone or the style is out of range.
    pub(crate) fn set_style(&self, id: &str, style: Style) -> bool {
        style.is_valid() && self.change(id, |note| note.style = style)
    }

    /// Store or remove the background picture (WebP in base64). `false` when
    /// the note is gone or the picture is too large.
    pub(crate) fn set_image(
        &self,
        db: &Database,
        id: &str,
        image: Option<&str>,
        now: i64,
    ) -> Result<bool> {
        let base64 = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=');
        let accepted =
            image.is_none_or(|image| image.len() <= MAX_IMAGE && image.bytes().all(base64));
        if !accepted || self.get(id).is_none() {
            return Ok(false);
        }
        let key = format!("{IMAGE_PREFIX}{id}");
        db.with(|conn| match image {
            Some(image) => settings::set_raw(conn, &key, image),
            None => settings::clear(conn, &key),
        })?;
        Ok(self.change(id, |note| {
            note.image = image.map(|_| now);
            note.written |= image.is_some();
        }))
    }

    pub(crate) fn image(&self, db: &Database, id: &str) -> Result<Option<String>> {
        db.with(|conn| settings::get_raw(conn, &format!("{IMAGE_PREFIX}{id}")))
    }

    /// Set the unfolded size from the settings window.
    pub(crate) fn resize(&self, id: &str, width: u32, height: u32) -> Option<Note> {
        let size = (width.clamp(200, 4000), height.clamp(120, 4000));
        self.change(id, |note| note.size = Some(size));
        self.get(id)
    }

    /// Whether this is the first request to close the note's window since it
    /// opened. The page then saves and closes; a second request means that it
    /// does not answer.
    pub(crate) fn first_close_request(&self, id: &str) -> bool {
        self.state().closing.insert(id.to_owned())
    }

    pub(crate) fn set_position(&self, id: &str, position: (i32, i32)) {
        self.change(id, |note| note.position = Some(position));
    }

    /// Remember a new window size; a folded note keeps its unfolded height.
    pub(crate) fn set_size(&self, id: &str, width: u32, height: u32) {
        self.change(id, |note| {
            let height = match note.size {
                _ if !note.content.folded => height,
                Some((_, unfolded)) => unfolded,
                None => return,
            };
            note.size = Some((width, height));
        });
    }

    /// Put a note on the desktop, out of the trash too.
    pub(crate) fn open(&self, id: &str) -> bool {
        self.change(id, |note| {
            note.open = true;
            note.trashed_at = None;
        })
    }

    /// Put a note away. One that was never written in is not worth keeping.
    pub(crate) fn close(&self, id: &str) {
        self.state().closing.remove(id);
        if self.get(id).is_some_and(|note| !note.written) {
            self.remove(id);
        } else {
            self.change(id, |note| {
                note.open = false;
                note.content.due = false;
            });
        }
    }

    pub(crate) fn trash(&self, id: &str, now: i64) {
        self.close(id);
        self.change(id, |note| {
            note.trashed_at = Some(now);
            note.content.remind_at = None;
        });
    }

    pub(crate) fn restore(&self, id: &str) {
        self.change(id, |note| note.trashed_at = None);
    }

    /// Delete for good; only a note in the trash.
    pub(crate) fn delete(&self, id: &str) -> bool {
        let trashed = self.get(id).is_some_and(|note| note.trashed_at.is_some());
        if trashed {
            self.remove(id);
        }
        trashed
    }

    fn remove(&self, id: &str) {
        let mut state = self.state();
        state.notes.remove(id);
        state.dirty.insert(id.to_owned());
    }

    /// Reminders whose time has come, marked due. Each goes off once, also
    /// when its time passed while the app was closed.
    pub(crate) fn ring(&self, now: i64) -> Vec<Note> {
        let mut state = self.state();
        let State { notes, dirty, .. } = &mut *state;
        notes
            .values_mut()
            .filter(|note| note.trashed_at.is_none())
            .filter(|note| note.content.remind_at.is_some_and(|at| at <= now))
            .map(|note| {
                note.content.remind_at = None;
                note.content.due = true;
                note.open = true;
                dirty.insert(note.id.clone());
                note.clone()
            })
            .collect()
    }

    pub(crate) fn is_dirty(&self) -> bool {
        !self.state().dirty.is_empty()
    }

    /// Write what changed since the last time; kept for a retry when it fails.
    pub(crate) fn flush(&self, db: &Database) -> Result<()> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let rows: Vec<(String, Option<Note>)> = {
            let mut state = self.state();
            std::mem::take(&mut state.dirty)
                .into_iter()
                .map(|id| {
                    let note = state.notes.get(&id).cloned();
                    (id, note)
                })
                .collect()
        };
        if rows.is_empty() {
            return Ok(());
        }
        let written = db.with(|conn| {
            let transaction = conn.unchecked_transaction()?;
            for (id, note) in &rows {
                let key = format!("{KEY_PREFIX}{id}");
                match note {
                    Some(note) => settings::set_json(&transaction, &key, note)?,
                    None => {
                        settings::clear(&transaction, &key)?;
                        settings::clear(&transaction, &format!("{IMAGE_PREFIX}{id}"))?;
                    }
                }
            }
            Ok(transaction.commit()?)
        });
        if written.is_err() {
            let ids = rows.into_iter().map(|(id, _)| id);
            self.state().dirty.extend(ids);
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db;

    fn database() -> Database {
        Database::new(db::open_in_memory().unwrap())
    }

    fn text(text: &str) -> Content {
        Content {
            text: text.into(),
            ..Content::default()
        }
    }

    fn write(service: &NotesService, words: &str) -> String {
        let id = service.create(1).unwrap().id;
        assert!(service.edit(&id, text(words), 2));
        id
    }

    #[test]
    fn notes_come_back_after_a_restart_and_a_damaged_row_costs_only_itself() {
        let db = database();
        let service = NotesService::load(&db);
        let id = write(&service, "☑ milk\n☐ bread");
        service.set_position(&id, (-1500, 40));
        service.flush(&db).unwrap();
        db.with(|conn| settings::set_raw(conn, "note.broken", "{\"paper\":\"gold\"}"))
            .unwrap();

        let again = NotesService::load(&db);
        let notes = again.list();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title(), "milk");
        assert_eq!(notes[0].position, Some((-1500, 40)));
        assert!(notes[0].open);
        let broken = db.with(|conn| settings::get_raw(conn, "note.broken"));
        assert!(broken.unwrap().is_some(), "left for a version that reads it");
    }

    #[test]
    fn closing_keeps_a_note_and_only_the_trash_deletes_it() {
        let db = database();
        let service = NotesService::load(&db);
        let id = write(&service, "keep me");
        service.close(&id);
        assert!(!service.get(&id).unwrap().open);
        assert!(!service.delete(&id), "not in the trash");
        service.trash(&id, 5);
        service.restore(&id);
        assert!(service.get(&id).unwrap().trashed_at.is_none());
        service.trash(&id, 6);
        service.flush(&db).unwrap();
        assert!(service.delete(&id));
        service.flush(&db).unwrap();
        assert!(NotesService::load(&db).list().is_empty());

        let blank = service.create(7).unwrap().id;
        service.close(&blank);
        assert!(service.get(&blank).is_none(), "nothing was written in it");
        assert!(!service.edit(&blank, text("late"), 8), "said, not swallowed");

        let emptied = write(&service, "cut by accident");
        service.edit(&emptied, text(""), 9);
        service.close(&emptied);
        assert!(service.get(&emptied).is_some());
    }

    #[test]
    fn a_reminder_goes_off_once_even_when_late() {
        let service = NotesService::default();
        let id = write(&service, "call");
        let content = Content {
            remind_at: Some(100),
            ..text("call")
        };
        service.edit(&id, content.clone(), 3);
        service.close(&id);
        assert!(service.needs_the_app());
        assert!(service.ring(99).is_empty());
        let rung = service.ring(5000);
        assert_eq!(rung.len(), 1);
        assert!(rung[0].open && rung[0].content.due);
        assert!(service.ring(5001).is_empty());

        // A save that left the window before the reminder went off.
        service.edit(&id, content.clone(), 5001);
        assert!(service.get(&id).unwrap().content.due);
        assert!(service.ring(5002).is_empty());
        service.trash(&id, 5003);
        service.edit(&id, Content { remind_at: Some(9000), ..content }, 5004);
        assert!(service.ring(9001).is_empty(), "the trash stays quiet");
    }

    #[test]
    fn a_note_tied_to_an_app_shows_with_it_or_when_due() {
        let mut note = Note::default();
        assert_eq!(note.visible_with("chrome"), None);
        note.content.app = Some("photoshop".into());
        assert_eq!(note.visible_with("chrome"), Some(false));
        assert_eq!(note.visible_with("photoshop"), Some(true));
        note.content.due = true;
        assert_eq!(note.visible_with("chrome"), Some(true));
    }

    #[test]
    fn folding_keeps_the_unfolded_height() {
        let service = NotesService::default();
        let id = write(&service, "roll");
        service.set_size(&id, 300, 400);
        let folded = Content {
            folded: true,
            ..text("roll")
        };
        service.edit(&id, folded, 3);
        service.set_size(&id, 300, 36);
        assert_eq!(service.get(&id).unwrap().size, Some((300, 400)));
    }

    #[test]
    fn a_new_note_takes_over_the_last_look_but_not_the_picture() {
        let db = database();
        let service = NotesService::load(&db);
        let id = write(&service, "first");
        let style = Style {
            font: "Tahoma".into(),
            opacity: 56,
            color: Some("#e1bee7".into()),
            ..Style::default()
        };
        assert!(service.set_style(&id, style.clone()));
        for broken in [
            Style { opacity: 0, ..style.clone() },
            Style { ink: Some("red;".into()), ..style.clone() },
            Style { font: "a\", url(x)".into(), ..style.clone() },
        ] {
            assert!(!service.set_style(&id, broken));
        }
        assert!(service.set_image(&db, &id, Some("UklGRg=="), 3).unwrap());
        assert!(!service.set_image(&db, &id, Some("<svg>"), 4).unwrap());
        service.flush(&db).unwrap();

        let service = NotesService::load(&db);
        assert_eq!(service.list().len(), 1, "a picture is not a note");
        assert_eq!(service.get(&id).unwrap().image, Some(3));
        let next = service.create(5).unwrap();
        assert_eq!((next.style, next.image), (style, None));

        service.trash(&id, 6);
        assert!(service.image(&db, &id).unwrap().is_some());
        service.delete(&id);
        service.flush(&db).unwrap();
        assert_eq!(service.image(&db, &id).unwrap(), None);
    }

    #[test]
    fn formatting_is_kept_beside_the_text_and_old_notes_have_none() {
        let db = database();
        let old = r#"{"text":"plain","paper":"sky","open":true}"#;
        db.with(|conn| settings::set_raw(conn, "note.old", old)).unwrap();
        let service = NotesService::load(&db);
        assert!(service.get("old").unwrap().content.marks.is_empty());

        let mark = |value: &str| Mark {
            from: 0,
            to: 5,
            kind: MarkKind::Highlight,
            value: value.into(),
        };
        let marked = |value| Content {
            marks: vec![mark(value)],
            ..text("plain")
        };
        assert!(!service.edit("old", marked("x y\""), 2));
        assert!(service.edit("old", marked("yellow"), 3));
        service.flush(&db).unwrap();
        let note = NotesService::load(&db).get("old").unwrap();
        assert_eq!(note.content, marked("yellow"));
        assert_eq!(note.updated_at, 3);
    }

    #[test]
    fn an_oversized_text_is_refused_and_the_old_one_stays() {
        let service = NotesService::default();
        let id = write(&service, "short");
        let long = "x".repeat(MAX_TEXT_CHARS + 1);
        assert!(!service.edit(&id, text(&long), 9));
        assert_eq!(service.get(&id).unwrap().content.text, "short");
    }
}
