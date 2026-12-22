//! Tray icon: countdown tooltip, timer cancel, and quick display controls, so
//! none of them needs the window (module spec 01).

use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::core::platform::displays::Topology;
use crate::core::platform::{confirm_within, PanelLauncher, SystemPanelLauncher, SystemRegistry};
use crate::core::{db::Database, settings};
use crate::modules::displays::{Change, DisplaysService, DisplaysView, Refusal};
use crate::modules::monitor_brightness::{tray_profiles, MonitorBrightnessService};
use crate::modules::notes::window as notes;
use crate::modules::shutdown_timer::{format_remaining, ShutdownTimer};

const TRAY_ID: &str = "winknife-tray";
const ITEM_SHOW: &str = "show";
const ITEM_CANCEL: &str = "cancel-timer";
const ITEM_QUIT: &str = "quit";
const ITEM_BRIGHTNESS: &str = "brightness-open";
const ITEM_BRIGHTNESS_UNDO: &str = "brightness-undo";
const BRIGHTNESS_PREFIX: &str = "brightness-profile:";
const ITEM_NOTE_NEW: &str = "note-new";
const ITEM_NOTES_SHOW: &str = "notes-show";
const ITEM_DISPLAYS: &str = "displays-open";
const ITEM_DISPLAYS_UNDO: &str = "displays-undo";
const ITEM_DISPLAYS_CAST: &str = "displays-cast";
const TOPOLOGY_PREFIX: &str = "displays-mode:";
const DISPLAY_PREFIX: &str = "displays-screen:";
const PRESET_PREFIX: &str = "displays-preset:";

/// The Windows + P choices, in its order.
const TOPOLOGIES: [(&str, Topology, &str, &str); 4] = [
    (
        "internal",
        Topology::Internal,
        "PC screen only",
        "Yalnızca bilgisayar ekranı",
    ),
    ("clone", Topology::Clone, "Duplicate", "Yinele"),
    ("extend", Topology::Extend, "Extend", "Genişlet"),
    (
        "external",
        Topology::External,
        "Second screen only",
        "Yalnızca ikinci ekran",
    ),
];

/// Windows' own list of wireless displays (Windows + K).
const CAST_URI: &str = "ms-settings-connectabledevices:devicediscovery";
/// How long a new display layout waits for a yes before the old one returns.
const CONFIRM_SECS: u32 = 15;

/// The interface language, stored because the tray also starts without a window.
const KEY_LOCALE: &str = "app.tray_locale";

pub(crate) fn turkish<R: Runtime>(app: &AppHandle<R>) -> bool {
    crate::managed_database(app)
        .and_then(|db| db.with(|conn| settings::get_raw(conn, KEY_LOCALE)).ok())
        .flatten()
        .is_some_and(|locale| locale == "tr")
}

/// Menu text: `&` would underline the next letter.
fn plain(text: &str) -> String {
    text.replace('&', "&&")
}

fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let tr = turkish(app);
    let item = |id: &str, english: &str, turkish: &str| {
        let text = if tr { turkish } else { english };
        MenuItem::with_id(app, id, text, true, None::<&str>)
    };
    Menu::with_items(
        app,
        &[
            &item(ITEM_SHOW, "Open WinKnife", "WinKnife'ı aç")?,
            &item(ITEM_CANCEL, "Cancel timer", "Zamanlayıcıyı iptal et")?,
            &PredefinedMenuItem::separator(app)?,
            &item(ITEM_NOTE_NEW, "New note", "Yeni not")?,
            &item(ITEM_NOTES_SHOW, "Bring notes to front", "Notları öne getir")?,
            &PredefinedMenuItem::separator(app)?,
            &displays_menu(app, tr)?,
            &brightness_menu(app, tr)?,
            &PredefinedMenuItem::separator(app)?,
            &item(ITEM_QUIT, "Quit", "Çıkış")?,
        ],
    )
}

fn displays_menu<R: Runtime>(app: &AppHandle<R>, tr: bool) -> tauri::Result<Submenu<R>> {
    let menu = Submenu::new(app, if tr { "Ekranlar" } else { "Displays" }, true)?;
    let separator = || PredefinedMenuItem::separator(app);
    let view = displays_view(app).unwrap_or_else(|error| {
        tracing::warn!(%error, "could not read the displays for the tray");
        DisplaysView::default()
    });
    let several = view.displays.len() > 1;
    for (id, topology, english, turkish) in TOPOLOGIES {
        menu.append(&CheckMenuItem::with_id(
            app,
            format!("{TOPOLOGY_PREFIX}{id}"),
            if tr { turkish } else { english },
            several,
            view.topology == Some(topology),
            None::<&str>,
        )?)?;
    }
    if several {
        menu.append(&separator()?)?;
        let active = view
            .displays
            .iter()
            .filter(|row| row.placement.is_some())
            .count();
        for row in &view.displays {
            let name = match (&row.name, row.internal, tr) {
                (Some(name), ..) => plain(name),
                (None, true, true) => "Dahili ekran".to_owned(),
                (None, true, false) => "Built-in screen".to_owned(),
                (None, false, true) => "Ekran".to_owned(),
                (None, false, false) => "Display".to_owned(),
            };
            let on = row.placement.is_some();
            menu.append(&CheckMenuItem::with_id(
                app,
                format!("{DISPLAY_PREFIX}{}", row.id),
                name,
                // The last screen cannot be turned off.
                !on || active > 1,
                on,
                None::<&str>,
            )?)?;
        }
    }
    if !view.presets.is_empty() {
        menu.append(&separator()?)?;
        for preset in &view.presets {
            menu.append(&CheckMenuItem::with_id(
                app,
                format!("{PRESET_PREFIX}{}", preset.id),
                plain(&preset.name),
                preset.available,
                preset.current,
                None::<&str>,
            )?)?;
        }
    }
    menu.append(&separator()?)?;
    for (id, english, turkish, enabled) in [
        (ITEM_DISPLAYS_UNDO, "Undo", "Geri al", view.can_undo),
        (
            ITEM_DISPLAYS_CAST,
            "Wireless display…",
            "Kablosuz ekran…",
            true,
        ),
        (
            ITEM_DISPLAYS,
            "Presets and layout…",
            "Ön ayarlar ve düzen…",
            true,
        ),
    ] {
        let text = if tr { turkish } else { english };
        menu.append(&MenuItem::with_id(app, id, text, enabled, None::<&str>)?)?;
    }
    Ok(menu)
}

fn brightness_menu<R: Runtime>(app: &AppHandle<R>, tr: bool) -> tauri::Result<Submenu<R>> {
    let menu = Submenu::new(app, if tr { "Parlaklık" } else { "Brightness" }, true)?;
    let append =
        |id: &str, text: &str| menu.append(&MenuItem::with_id(app, id, text, true, None::<&str>)?);
    let profile = |id: &str, text: &str| append(&format!("{BRIGHTNESS_PREFIX}{id}"), text);
    append(
        ITEM_BRIGHTNESS,
        if tr {
            "Denetimleri aç"
        } else {
            "Open controls"
        },
    )?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    for (id, english, turkish) in [
        ("game", "Game", "Oyun"),
        ("reading", "Reading", "Okuma"),
        ("night", "Night", "Gece"),
    ] {
        profile(id, if tr { turkish } else { english })?;
    }
    if let Some(db) = app.try_state::<Arc<Database>>() {
        match tray_profiles(&db) {
            Ok(profiles) => {
                for (id, name) in profiles {
                    profile(&id, &plain(&name))?;
                }
            }
            Err(error) => tracing::warn!(%error, "could not load tray display profiles"),
        }
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    for id in ["25", "50", "75", "100"] {
        profile(
            id,
            &if tr {
                format!("%{id}")
            } else {
                format!("{id}%")
            },
        )?;
    }
    append(ITEM_BRIGHTNESS_UNDO, if tr { "Geri al" } else { "Undo" })?;
    Ok(menu)
}

/// Rebuild the menu from what is true now. Harmless without a tray.
pub(crate) fn refresh<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        tray.set_menu(Some(menu(app)?))?;
    }
    Ok(())
}

/// Switch the menu to the interface language and remember it.
pub(crate) fn set_locale<R: Runtime>(app: &AppHandle<R>, locale: &str) -> tauri::Result<()> {
    if let Some(db) = crate::managed_database(app) {
        if let Err(error) = db.with(|conn| settings::set_raw(conn, KEY_LOCALE, locale)) {
            tracing::warn!(%error, "the tray language could not be saved");
        }
    }
    rename_in_new_menu(app);
    refresh(app)
}

/// The "Sticky note" entry in Explorer's New menu follows the language too.
fn rename_in_new_menu<R: Runtime>(app: &AppHandle<R>) {
    let Ok(exe) = std::env::current_exe().map(|exe| exe.display().to_string()) else {
        return;
    };
    let renamed = crate::new_menu::enabled(&SystemRegistry, &exe).and_then(|on| {
        if on {
            crate::new_menu::set(&SystemRegistry, &exe, true, turkish(app))?;
        }
        Ok(())
    });
    if let Err(error) = renamed {
        tracing::warn!(%error, "the New menu entry could not be renamed");
    }
}

/// Build the tray and its menu.
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(
            app.default_window_icon()
                .cloned()
                .ok_or_else(|| tauri::Error::UnknownPath)?,
        )
        .tooltip("WinKnife")
        .menu(&menu(app)?)
        .show_menu_on_left_click(true)
        .on_menu_event(handle_menu_event)
        .build(app)?;
    Ok(())
}

fn handle_menu_event(app: &AppHandle, event: MenuEvent) {
    let id = event.id().as_ref();
    match id {
        ITEM_SHOW => crate::show_main(app),
        ITEM_CANCEL => cancel_timer(app),
        ITEM_BRIGHTNESS => open_module(app, "monitor-brightness"),
        ITEM_BRIGHTNESS_UNDO => change_brightness(app, None),
        ITEM_NOTE_NEW => new_note(app),
        ITEM_NOTES_SHOW => notes::show_all(app),
        ITEM_DISPLAYS => open_module(app, "displays"),
        ITEM_DISPLAYS_UNDO => displays_clicked(app, Change::Undo),
        ITEM_DISPLAYS_CAST => {
            if let Err(error) = open_cast() {
                tracing::warn!(%error, "the wireless display list did not open");
            }
        }
        ITEM_QUIT => crate::quit_app(app),
        _ => {
            if let Some(profile) = id.strip_prefix(BRIGHTNESS_PREFIX) {
                change_brightness(app, Some(profile.to_owned()));
            } else if let Some(mode) = id.strip_prefix(TOPOLOGY_PREFIX) {
                if let Some((_, topology, ..)) = TOPOLOGIES.iter().find(|row| row.0 == mode) {
                    displays_clicked(
                        app,
                        Change::Topology {
                            topology: *topology,
                        },
                    );
                }
            } else if let Some(display) = id.strip_prefix(DISPLAY_PREFIX) {
                toggle_display(app, display.to_owned());
            } else if let Some(preset) = id.strip_prefix(PRESET_PREFIX) {
                displays_clicked(
                    app,
                    Change::Preset {
                        id: preset.to_owned(),
                    },
                );
            } else {
                tracing::debug!(item = id, "unhandled tray menu item");
            }
        }
    }
}

/// Start a note, or show the list when it is full.
pub(crate) fn new_note<R: Runtime>(app: &AppHandle<R>) {
    if !notes::create(app) {
        open_module(app, "notes");
    }
}

fn open_module<R: Runtime>(app: &AppHandle<R>, module: &str) {
    crate::record_launch_route(
        app,
        &crate::LaunchArgs {
            module: Some(module.to_owned()),
            ..Default::default()
        },
    );
    crate::show_main(app);
    let _ = app.emit(crate::LAUNCH_NAVIGATE, ());
}

/// Open Windows' own list of wireless displays.
pub(crate) fn open_cast() -> crate::core::error::Result<()> {
    SystemPanelLauncher.open(Path::new(CAST_URI), None)
}

fn displays_view<R: Runtime>(app: &AppHandle<R>) -> Result<DisplaysView, Refusal> {
    match (
        app.try_state::<Arc<DisplaysService>>(),
        crate::managed_database(app),
    ) {
        (Some(service), Some(db)) => service.view(&db),
        _ => Err(Refusal::Failed("the display service is not running".into())),
    }
}

/// Make a display change, ask whether a new layout is usable, then update the
/// tray and the page. Blocks while the question is open; not for the UI thread.
/// Returns whether the change stayed.
pub(crate) fn change_displays<R: Runtime>(
    app: &AppHandle<R>,
    change: &Change,
) -> Result<bool, Refusal> {
    let (Some(service), Some(db)) = (
        app.try_state::<Arc<DisplaysService>>(),
        crate::managed_database(app),
    ) else {
        return Err(Refusal::Failed("the display service is not running".into()));
    };
    let result = service.change(&db, change, || {
        let text = if turkish(app) {
            format!("Ekran düzeni değişti. Böyle kalsın mı?\n\nYanıt gelmezse {CONFIRM_SECS} saniye sonra eski düzene dönülür.")
        } else {
            format!("The display layout changed. Keep it?\n\nWithout an answer the old layout returns in {CONFIRM_SECS} seconds.")
        };
        confirm_within("WinKnife", &text, CONFIRM_SECS)
    });
    displays_changed(app);
    result
}

fn displays_clicked(app: &AppHandle, change: Change) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(refusal) = change_displays(&app, &change) {
            report_refusal(&app, &refusal);
        }
    });
}

/// The click means "the other state", whatever the menu showed.
fn toggle_display(app: &AppHandle, id: String) {
    let on = displays_view(app).is_ok_and(|view| {
        view.displays
            .iter()
            .any(|row| row.id == id && row.placement.is_some())
    });
    displays_clicked(app, Change::Display { id, on: !on });
}

/// The menu is gone by the time a change fails, so say it in a notification.
fn report_refusal(app: &AppHandle, refusal: &Refusal) {
    use tauri_plugin_notification::NotificationExt;

    tracing::warn!(%refusal, "tray display change failed");
    let body = if turkish(app) {
        match refusal {
            Refusal::LastDisplay => "En az bir ekran açık kalmalı.",
            Refusal::NotConnected => "Bu düzendeki ekranlardan biri bağlı değil.",
            Refusal::Busy => "Son ekran değişikliği hâlâ yanıt bekliyor.",
            _ => "Windows ekran değişikliğini kabul etmedi.",
        }
        .to_owned()
    } else {
        refusal.to_string()
    };
    let notification = app.notification().builder().title("WinKnife").body(body);
    if let Err(error) = notification.show() {
        tracing::debug!(%error, "display notification was not shown");
    }
}

/// Bring the menu and the page up to date after a display change. Windows
/// sends several messages per change, so only the last of a burst does work.
pub(crate) fn displays_changed<R: Runtime>(app: &AppHandle<R>) {
    static LATEST: AtomicU32 = AtomicU32::new(0);
    let mine = LATEST.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        if LATEST.load(Ordering::Relaxed) != mine {
            return;
        }
        if let Err(error) = refresh(&app) {
            tracing::warn!(%error, "the tray menu could not be updated");
        }
        let _ = app.emit("displays:changed", ());
        notes::keep_on_screen(&app);
    });
}

fn change_brightness(app: &AppHandle, profile: Option<String>) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(service) = app.try_state::<Arc<MonitorBrightnessService>>() else {
            return;
        };
        let result = if let Some(id) = profile {
            let Some(db) = app.try_state::<Arc<Database>>() else {
                return;
            };
            service.apply(&db, &id)
        } else {
            service.undo()
        };
        if let Err(error) = result {
            tracing::warn!(%error, "tray display request failed");
        }
        let _ = app.emit("monitor-brightness:changed", ());
    });
}

/// How many times the tray retries clearing the persisted timer before it
/// gives up and leaves the countdown running.
const CANCEL_ATTEMPTS: u32 = 3;

/// Cancel from the tray, in the same order the command uses: persistence
/// first, memory second.
///
/// This used to be `let _ = db.with(...)` *after* `timer.cancel()`, so a
/// failed write silently resurrected the shutdown on the next app start —
/// and the user, having watched the countdown disappear, had no way to know
/// (security review H3). The write is retried, and if it will not go
/// through the timer stays armed and the tooltip keeps counting, because a
/// visible timer the user can cancel again beats an invisible one that
/// comes back.
fn cancel_timer(app: &AppHandle) {
    let Some(db) = crate::managed_database(app) else {
        tracing::error!("no database is registered; the timer cannot be cancelled safely");
        return;
    };

    let mut last = None;
    for attempt in 1..=CANCEL_ATTEMPTS {
        match db.with(|conn| settings::clear(conn, settings::KEY_ACTIVE_TIMER)) {
            Ok(()) => {
                if let Some(timer) = app.try_state::<Arc<ShutdownTimer>>() {
                    timer.cancel();
                }
                set_tooltip(app, None);
                return;
            }
            Err(err) => {
                tracing::warn!(attempt, error = %err, "clearing the persisted timer failed");
                last = Some(err);
            }
        }
    }

    tracing::error!(
        error = ?last.map(|err| err.to_string()),
        "could not clear the persisted timer after {CANCEL_ATTEMPTS} attempts; \
         leaving it armed rather than letting it come back on the next start"
    );
}

/// Refresh the tooltip. `None` means no timer is armed.
pub fn set_tooltip(app: &AppHandle, remaining_secs: Option<i64>) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let text = match remaining_secs {
        Some(secs) => format!("WinKnife — {} left", format_remaining(secs)),
        None => "WinKnife".to_owned(),
    };
    // Asked every second: only a changed text is worth a call into Explorer.
    static SHOWN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let Ok(mut shown) = SHOWN.lock() else { return };
    if *shown == text {
        return;
    }
    shown.clone_from(&text);
    let _: Result<(), _> = TrayIcon::set_tooltip(&tray, Some(text));
}
