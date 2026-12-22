//! The windows of open notes. Every function hands window work to the main
//! thread, so commands, the tray and the ticker can all call them.

use std::sync::Arc;

use tauri::window::Color;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Runtime, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent, webview::NewWindowResponse,
};

use crate::core::platform::foreground;

use super::{Content, Layer, Note, NotesService, Paper};

/// Marks the windows that may call the `note_*` commands and nothing else.
pub(crate) const LABEL_PREFIX: &str = "note-";
const DEFAULT_SIZE: (u32, u32) = (280, 260);
const MIN_WIDTH: f64 = 200.0;
/// Height of a folded note: its header (`h-9` in the note page).
const HEADER: f64 = 36.0;
/// Tells the notes page that the list changed.
const LIST_CHANGED: &str = "notes:changed";
/// Tells a note's window that Rust changed the note.
const NOTE_CHANGED: &str = "note:changed";
/// Asks a note's window to save and close itself.
const NOTE_CLOSE: &str = "note:close";

pub(crate) fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn service<R: Runtime>(app: &AppHandle<R>) -> Option<Arc<NotesService>> {
    app.try_state::<Arc<NotesService>>()
        .map(|state| Arc::clone(&state))
}

fn open_notes<R: Runtime>(app: &AppHandle<R>) -> Vec<Note> {
    service(app).map_or_else(Vec::new, |notes| notes.open_notes())
}

fn window<R: Runtime>(app: &AppHandle<R>, id: &str) -> Option<WebviewWindow<R>> {
    app.get_webview_window(&format!("{LABEL_PREFIX}{id}"))
}

fn on_main<R: Runtime>(app: &AppHandle<R>, work: impl FnOnce(&AppHandle<R>) + Send + 'static) {
    let handle = app.clone();
    if let Err(error) = app.run_on_main_thread(move || work(&handle)) {
        tracing::warn!(%error, "notes: window work was not scheduled");
    }
}

pub(crate) fn list_changed<R: Runtime>(app: &AppHandle<R>) {
    let _ = app.emit_to("main", LIST_CHANGED, ());
}

/// Start a new note. `false` when the list is full.
pub(crate) fn create<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(note) = service(app).and_then(|notes| notes.create(now())) else {
        return false;
    };
    show(app, note.id, true);
    true
}

/// Put a note on the desktop, or bring its window to the front.
pub(crate) fn show<R: Runtime>(app: &AppHandle<R>, id: String, focus: bool) {
    on_main(app, move |app| {
        let Some(notes) = service(app) else { return };
        if !notes.open(&id) {
            return;
        }
        let Some(note) = notes.get(&id) else { return };
        let window = match window(app, &id) {
            Some(window) => window,
            None => match build(app, &note, focus) {
                Ok(window) => window,
                Err(error) => {
                    tracing::warn!(%error, "notes: the window could not be opened");
                    return;
                }
            },
        };
        if let Ok(handle) = window.hwnd() {
            foreground::set_visible(handle, true);
            foreground::raise(handle, on_top(&note.content));
        }
        if focus {
            let _ = window.set_focus();
        }
        list_changed(app);
    });
}

/// Every open note, in front of the other windows.
pub(crate) fn show_all<R: Runtime>(app: &AppHandle<R>) {
    for note in open_notes(app) {
        show(app, note.id, false);
    }
}

/// Bring back the notes that were open when the app last quit, without taking
/// the focus.
pub(crate) fn restore<R: Runtime>(app: &AppHandle<R>) {
    on_main(app, |app| {
        for note in open_notes(app) {
            if window(app, &note.id).is_none() {
                if let Err(error) = build(app, &note, false) {
                    tracing::warn!(%error, "notes: a window could not be restored");
                }
            }
        }
    });
}

/// Take a note's window away; the note itself was already dealt with.
pub(crate) fn hide<R: Runtime>(app: &AppHandle<R>, id: &str) {
    let id = id.to_owned();
    on_main(app, move |app| {
        if let Some(window) = window(app, &id) {
            if let Err(error) = window.destroy() {
                tracing::warn!(%error, "notes: the window could not be closed");
            }
        }
        list_changed(app);
    });
}

/// Above other windows: by choice, or because the app it belongs to would
/// cover it.
fn on_top(content: &Content) -> bool {
    content.layer == Layer::Top || content.app.is_some()
}

/// Behind other windows, unless a reminder waits for an answer. Not tao's
/// `always_on_bottom`: that also refuses to lift the note to be read or edited.
fn on_desktop(content: &Content) -> bool {
    content.layer == Layer::Desktop && !on_top(content) && !content.due
}

fn size(note: &Note) -> LogicalSize<f64> {
    let (width, height) = note.size.unwrap_or(DEFAULT_SIZE);
    let height = if note.content.folded {
        HEADER
    } else {
        f64::from(height)
    };
    LogicalSize::new(f64::from(width), height)
}

/// Shown until the page paints, so a note does not flash white. The same
/// colours as `src/lib/notes.ts`.
fn paper(paper: Paper) -> Color {
    let (r, g, b) = match paper {
        Paper::Straw => (0xF3, 0xE4, 0xA6),
        Paper::Shell => (0xF2, 0xC9, 0xBC),
        Paper::Sage => (0xC9, 0xD8, 0xB6),
        Paper::Sky => (0xBB, 0xD8, 0xE2),
        Paper::Lilac => (0xD5, 0xCB, 0xE3),
        Paper::Ink => (0x2C, 0x31, 0x3A),
    };
    Color(r, g, b, 0xFF)
}

fn build<R: Runtime>(
    app: &AppHandle<R>,
    note: &Note,
    focus: bool,
) -> tauri::Result<WebviewWindow<R>> {
    let content = &note.content;
    let size = size(note);
    let window = WebviewWindowBuilder::new(
        app,
        format!("{LABEL_PREFIX}{}", note.id),
        WebviewUrl::App("note".into()),
    )
    .title("WinKnife")
    .inner_size(size.width, size.height)
    .min_inner_size(MIN_WIDTH, HEADER)
    .visible(false)
    .decorations(false)
    .shadow(true)
    .resizable(!content.folded)
    .maximizable(false)
    .minimizable(false)
    .skip_taskbar(true)
    .focused(focus)
    .always_on_top(on_top(content))
    .background_color(paper(content.paper))
    // Text dragged from another app drops into the page.
    .disable_drag_drop_handler()
    .additional_browser_args(crate::BROWSER_ARGS)
    // A dropped link or file must not replace the note.
    .on_navigation(|url| url.path() == "/note" && matches!(url.host_str(), Some("tauri.localhost" | "localhost")))
    .on_new_window(|_, _| NewWindowResponse::Deny)
    .build()?;
    let position = place(app, note);
    window.set_position(position)?;
    if let (None, Some(notes)) = (note.position, service(app)) {
        notes.set_position(&note.id, (position.x, position.y));
    }
    window.show()?;
    if on_desktop(content) {
        foreground::send_to_back(window.hwnd()?);
    }

    let handle = app.clone();
    let id = note.id.clone();
    window.on_window_event(move |event| handle_event(&handle, &id, event));
    Ok(window)
}

fn handle_event<R: Runtime>(app: &AppHandle<R>, id: &str, event: &WindowEvent) {
    let Some(notes) = service(app) else { return };
    match event {
        // Alt+F4. The page may hold text it has not sent yet, so it closes
        // itself; asked twice, the window goes without it.
        WindowEvent::CloseRequested { api, .. } => {
            if notes.first_close_request(id) {
                api.prevent_close();
                let _ = app.emit_to(format!("{LABEL_PREFIX}{id}"), NOTE_CLOSE, ());
            } else {
                notes.close(id);
                list_changed(app);
            }
        }
        // Only the user's own moves count, made with the note in front. Windows
        // and `keep_on_screen` also move notes when a screen goes away, and
        // those return to their place with the screen.
        WindowEvent::Moved(position) => {
            let handle = window(app, id).and_then(|window| window.hwnd().ok());
            if handle.is_some_and(foreground::is_front) {
                notes.set_position(id, (position.x, position.y));
            }
        }
        WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
            if let Some(scale) = window(app, id).and_then(|window| window.scale_factor().ok()) {
                let size = size.to_logical::<u32>(scale);
                notes.set_size(id, size.width, size.height);
            }
        }
        // Editing lifts a desktop note above other windows; put it back.
        WindowEvent::Focused(false)
            if notes
                .get(id)
                .is_some_and(|note| on_desktop(&note.content)) =>
        {
            if let Some(handle) = window(app, id).and_then(|window| window.hwnd().ok()) {
                foreground::send_to_back(handle);
            }
        }
        _ => {}
    }
}

/// A monitor's work area in screen pixels: left, top, width, height.
type Area = (i32, i32, i32, i32);

/// Whether the middle of the header can be grabbed at this position.
fn reachable(position: (i32, i32), width: i32, header: i32, areas: &[Area]) -> bool {
    let (x, y) = (position.0 + width / 2, position.1 + header / 2);
    areas
        .iter()
        .any(|&(left, top, w, h)| (left..left + w).contains(&x) && (top..top + h).contains(&y))
}

fn area(monitor: &tauri::Monitor) -> Area {
    let work = monitor.work_area();
    (
        work.position.x,
        work.position.y,
        work.size.width.cast_signed(),
        work.size.height.cast_signed(),
    )
}

/// Where the note was, or a free spot when that is no longer on a screen.
fn place<R: Runtime>(app: &AppHandle<R>, note: &Note) -> PhysicalPosition<i32> {
    let monitors = app.available_monitors().unwrap_or_default();
    let areas: Vec<Area> = monitors.iter().map(area).collect();
    let current = app
        .cursor_position()
        .ok()
        .and_then(|cursor| app.monitor_from_point(cursor.x, cursor.y).ok().flatten())
        .or_else(|| monitors.first().cloned());
    let scale = current.as_ref().map_or(1.0, tauri::Monitor::scale_factor);
    let pixels = |length: f64| (length * scale).round() as i32;
    let width = pixels(size(note).width);
    if let Some(position) = note.position {
        if reachable(position, width, pixels(HEADER), &areas) {
            return position.into();
        }
    }
    let Some((left, top, w, _)) = current.as_ref().map(area) else {
        return (80, 80).into();
    };
    // Down the right edge of the screen in use, each a little further in.
    let others = open_notes(app).iter().filter(|n| n.id != note.id).count();
    let step = pixels(30.0 * (others % 8) as f64);
    (
        left + w - width - pixels(40.0) - step,
        top + pixels(48.0) + step,
    )
        .into()
}

/// Move notes back into reach after a screen was turned off or unplugged, and
/// back to their own place once it returns.
pub(crate) fn keep_on_screen<R: Runtime>(app: &AppHandle<R>) {
    on_main(app, |app| {
        let monitors = app.available_monitors().unwrap_or_default();
        let areas: Vec<Area> = monitors.iter().map(area).collect();
        for note in open_notes(app) {
            let Some(window) = window(app, &note.id) else {
                continue;
            };
            let (Ok(now), Ok(size), Ok(scale)) =
                (window.outer_position(), window.outer_size(), window.scale_factor())
            else {
                continue;
            };
            let place = place(app, &note);
            let home = note.position == Some((place.x, place.y));
            let header = (HEADER * scale).round() as i32;
            let in_reach = reachable((now.x, now.y), size.width.cast_signed(), header, &areas);
            if place != now && (home || !in_reach) {
                let _ = window.set_position(place);
            }
        }
    });
}

/// Take over an edit and let the window follow it. `false` when the text is
/// too long.
pub(crate) fn edit<R: Runtime>(app: &AppHandle<R>, id: &str, content: Content) -> bool {
    let Some(notes) = service(app) else {
        return false;
    };
    let Some(Note { content: old, .. }) = notes.get(id) else {
        return false;
    };
    if !notes.edit(id, content.clone(), now()) {
        return false;
    }
    list_changed(app);
    let stacking = |content: &Content| (on_top(content), on_desktop(content));
    let restacked = stacking(&old) != stacking(&content);
    let refolded = old.folded != content.folded;
    if restacked || refolded || old.paper != content.paper {
        let id = id.to_owned();
        on_main(app, move |app| {
            let Some(note) = service(app).and_then(|notes| notes.get(&id)) else {
                return;
            };
            let Some(window) = window(app, &id) else {
                return;
            };
            let _ = window.set_background_color(Some(paper(note.content.paper)));
            if refolded {
                let _ = window.set_resizable(!note.content.folded);
                let _ = window.set_size(size(&note));
            }
            if restacked {
                let _ = window.set_always_on_top(on_top(&note.content));
                if let (true, Ok(handle)) = (on_desktop(&note.content), window.hwnd()) {
                    foreground::send_to_back(handle);
                }
            }
        });
    }
    true
}

/// Once a second: reminders, notes that follow an app, and saving.
pub(crate) fn tick<R: Runtime>(app: &AppHandle<R>) {
    let Some(notes) = service(app) else { return };
    for note in notes.ring(now()) {
        let _ = app.emit_to(format!("{LABEL_PREFIX}{}", note.id), NOTE_CHANGED, &note);
        show(app, note.id.clone(), false);
        remind(app, &note);
    }
    let tied: Vec<Note> = notes
        .open_notes()
        .into_iter()
        .filter(|note| note.content.app.is_some())
        .collect();
    if !tied.is_empty() {
        if let Some(front) = foreground::front_app() {
            on_main(app, move |app| {
                for note in tied {
                    let handle = window(app, &note.id).and_then(|window| window.hwnd().ok());
                    if let (Some(handle), Some(visible)) = (handle, note.visible_with(&front)) {
                        foreground::set_visible(handle, visible);
                    }
                }
            });
        }
    }
    if notes.is_dirty() {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || flush(&app));
    }
}

/// Save now what the next tick would.
pub(crate) fn flush<R: Runtime>(app: &AppHandle<R>) {
    if let (Some(notes), Some(db)) = (service(app), crate::managed_database(app)) {
        if let Err(error) = notes.flush(&db) {
            tracing::warn!(%error, "notes: saving failed, trying again");
        }
    }
}

fn remind<R: Runtime>(app: &AppHandle<R>, note: &Note) {
    use tauri_plugin_notification::NotificationExt;

    let heading = if crate::tray::turkish(app) {
        "Hatırlatma"
    } else {
        "Reminder"
    };
    let body: String = note.title().chars().take(200).collect();
    let notification = app.notification().builder().title(heading).body(body);
    if let Err(error) = notification.show() {
        tracing::debug!(%error, "reminder notification was not shown");
    }
}

#[cfg(test)]
mod tests {
    use super::reachable;

    #[test]
    fn a_note_stays_where_its_header_can_be_grabbed() {
        let areas = [(0, 0, 1920, 1040), (-1920, 0, 1920, 1080)];
        assert!(reachable((-300, 20), 280, 36, &areas));
        assert!(reachable((1700, 500), 280, 36, &areas), "partly off");
        assert!(!reachable((1900, 500), 280, 36, &areas), "middle is off");
        assert!(!reachable((2500, 20), 280, 36, &areas), "screen is off");
        assert!(!reachable((100, 1035), 280, 36, &areas), "under the taskbar");
    }
}
