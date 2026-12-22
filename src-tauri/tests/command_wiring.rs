//! **Does the app the WebView talks to actually work?**
//!
//! Nothing else in this repository asks that question. 486 unit tests exercised
//! command *bodies* and `core` logic; every one of them passed while every
//! single command in the app failed on its first invocation with
//!
//! ```text
//! state not managed for field `db` on command `start_scan`.
//! You must call `.manage()` before using this command
//! ```
//!
//! because `lib.rs` registered an `Arc<Database>` and `commands.rs` asked for a
//! `Database`. Tauri resolves managed state by `TypeId`, so those are two
//! unrelated keys — and because the lookup happens at runtime, `cargo check`,
//! `cargo clippy` and the whole unit suite were blind to it. A test of a command
//! body can never catch this: the wiring *is* the thing that broke.
//!
//! So this file stands a real Tauri app up on [`winknife_lib::manage_state`] and
//! [`winknife_lib::invoke_handler`] — the same two functions `run()` calls, not
//! a copy of them — and dispatches every registered command through the real
//! IPC path.
//!
//! # What is asserted, and what deliberately is not
//!
//! Most of these commands want a real machine and will legitimately fail here:
//! an unknown scan id, an empty quarantine, a startup entry that does not exist.
//! A failing command is fine. What is not fine is a command that never *ran*:
//!
//! 1. no response may contain `state not managed` — the wiring bug;
//! 2. no response may contain `invalid args` — which would mean the probe's
//!    arguments stopped at deserialization and the state lookup in (1) was never
//!    reached, i.e. the probe silently proves nothing.
//!
//! (2) is what keeps this file from rotting into a test that passes for the
//! wrong reason. Argument parameters are resolved in declaration order, so a
//! command like `start_scan(app, module_id: String, …, db: State<…>)` has to get
//! a well-formed `moduleId` before it can possibly reach `db`.
//!
//! # Coverage is enforced, not maintained by hand
//!
//! Three lists have to agree, and two of the tests below do nothing but check
//! that: the `#[tauri::command]` functions in `commands.rs`, the
//! `generate_handler!` list in `lib.rs`, and the probe table here. Adding a
//! command to the app without giving it a probe fails
//! [`every_registered_command_has_a_probe`]; writing one and forgetting to
//! register it fails [`every_declared_command_is_registered`].
//!
//! # Safety
//!
//! An integration test binary links the library without `cfg(test)`, so the OS
//! guards that matter here are the runtime ones: `real_os_effects_armed()` is
//! false in any process that is not `run()`, which is what stops
//! `reveal_in_explorer` opening a window and `startup_enable` writing to
//! `HKCU\…\Run` (security review H5). Everything else is pointed at a tempdir:
//! the database, the quarantine, the logs, and every path a probe passes in.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::json;
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{mock_builder, mock_context, noop_assets, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::WebviewWindowBuilder;

/// The failure this file exists to catch, verbatim from `tauri::State`'s
/// `CommandArg` impl.
const STATE_NOT_MANAGED: &str = "state not managed";

/// Tauri's argument-deserialization failure. Seeing this means the probe never
/// got as far as the state lookup, so its verdict is worthless.
const INVALID_ARGS: &str = "invalid args";

/// One command, and arguments good enough to reach its `State` parameters.
struct Probe {
    /// The name the WebView invokes.
    command: &'static str,
    /// The IPC payload. Every parameter declared *before* a `State` one has to
    /// deserialize from this, or the command stops early and proves nothing.
    args: serde_json::Value,
}

/// The probe table: one entry per registered command, checked for completeness
/// by [`every_registered_command_has_a_probe`].
///
/// Values are chosen to be refused early and cheaply — an unknown module id, a
/// nil scan id, an empty sandbox directory — so that the command resolves all of
/// its state and then declines to do real work. Nothing here scans the
/// developer's machine (CONVENTIONS.md).
fn probes(sandbox: &Path) -> Vec<Probe> {
    let root = sandbox.to_string_lossy().into_owned();
    // Nil, so every id-taking command is asked about something that cannot exist.
    let nil = uuid::Uuid::nil().to_string();

    vec![
        Probe {
            command: "list_modules",
            args: json!({}),
        },
        Probe {
            command: "wallpaper_get",
            args: json!({}),
        },
        Probe {
            command: "wallpaper_save",
            args: json!({ "preferences": { "fps": 0 } }),
        },
        Probe {
            command: "wallpaper_import",
            args: json!({ "source": &root }),
        },
        Probe {
            command: "wallpaper_set_layout",
            args: json!({ "id": "probe-missing-package", "layout": "per-monitor" }),
        },
        Probe {
            command: "close_behavior_get",
            args: json!({}),
        },
        Probe {
            command: "close_behavior_set",
            args: json!({ "behavior": "ask" }),
        },
        // "ask" is refused before anything runs; "quit" would end the test process.
        Probe {
            command: "window_close_choice",
            args: json!({ "choice": "ask", "remember": false }),
        },
        Probe {
            command: "wallpaper_thumbnail",
            args: json!({ "id": "pilot" }),
        },
        Probe {
            command: "wallpaper_unlist",
            args: json!({ "id": "pilot" }),
        },
        // Read-only: lists Steam's Wallpaper Engine folders, writes nothing.
        Probe {
            command: "wallpaper_workshop_list",
            args: json!({}),
        },
        Probe {
            command: "wallpaper_workshop_preview",
            args: json!({ "path": &root }),
        },
        Probe {
            command: "dashboard_summary",
            args: json!({}),
        },
        // Refused on the command's first line, after all six arguments resolve.
        Probe {
            command: "start_scan",
            args: json!({ "moduleId": "__wiring_probe__" }),
        },
        Probe {
            command: "cancel_scan",
            args: json!({ "scanId": nil }),
        },
        // An explicit root, or the command falls back to the profile folders and
        // hashes the developer's Documents.
        Probe {
            command: "start_duplicate_scan",
            args: json!({ "roots": [&root] }),
        },
        // Unknown scan id: refused after both states resolve.
        Probe {
            command: "set_folder_keep_rule",
            args: json!({ "scanId": nil, "groupId": "g", "rule": { "kind": "oldest" } }),
        },
        // An explicit root, or the command decodes the developer's Pictures.
        Probe {
            command: "start_similar_image_scan",
            args: json!({ "roots": [&root] }),
        },
        // Unknown scan id: refused after both states resolve.
        Probe {
            command: "set_similar_image_keeper",
            args: json!({ "scanId": nil, "groupId": "g", "keeperPath": &root }),
        },
        // Writes to the tempdir database only.
        Probe {
            command: "ignore_folder_group",
            args: json!({ "id": "__wiring_probe__" }),
        },
        Probe {
            command: "clear_ignored_folder_groups",
            args: json!({}),
        },
        // An explicit root, or the command scans the developer's profile.
        Probe {
            command: "start_empty_folder_scan",
            args: json!({ "root": &root }),
        },
        Probe {
            command: "start_uninstaller_scan",
            args: json!({ "roots": [&root] }),
        },
        Probe {
            command: "start_archiver_scan",
            args: json!({ "root": &root }),
        },
        // Unknown scan id: refused before any file is touched.
        Probe {
            command: "archive_files",
            args: json!({ "scanId": nil, "findingIds": [], "destination": &root }),
        },
        Probe {
            command: "treemap_drives",
            args: json!({}),
        },
        Probe {
            command: "treemap_scan",
            args: json!({ "root": &root }),
        },
        Probe {
            command: "treemap_children",
            args: json!({ "root": &root, "path": &root }),
        },
        Probe {
            command: "treemap_cached",
            args: json!({ "root": &root }),
        },
        // Reads metadata only; the tempdir root is a folder, so it is refused.
        Probe {
            command: "treemap_propose",
            args: json!({ "items": [{ "path": &root, "sizeBytes": 0, "modified": null }] }),
        },
        // Refused by `real_os_effects_armed()`, so no window opens.
        Probe {
            command: "reveal_in_explorer",
            args: json!({ "path": &root }),
        },
        Probe {
            command: "startup_scan",
            args: json!({}),
        },
        // An entry that does not exist: `set_enabled` returns
        // `UnknownStartupEntry` before it reaches the registry, which is itself
        // disarmed in this process.
        Probe {
            command: "startup_enable",
            args: json!({ "source": "currentUserRun", "key": "__wiring_probe__" }),
        },
        Probe {
            command: "tweaks_scan",
            args: json!({}),
        },
        // No undo record exists for it, so `undo` refuses before the registry.
        Probe {
            command: "tweaks_undo",
            args: json!({ "tweakId": "__wiring_probe__" }),
        },
        // Read-only: HKLM policy values are only read.
        Probe {
            command: "tweaks_update_status",
            args: json!({}),
        },
        // Writes a profile into the sandbox only.
        Probe {
            command: "profile_export",
            args: json!({ "path": sandbox.join("profile.json") }),
        },
        // A missing file: refused after every state resolves, nothing stored.
        Probe {
            command: "profile_preview",
            args: json!({ "path": sandbox.join("missing-profile.json") }),
        },
        Probe {
            command: "context_menu_scan",
            args: json!({}),
        },
        // No undo record exists for it, so `undo` refuses before the registry.
        Probe {
            command: "context_menu_undo",
            args: json!({ "entryId": "__wiring_probe__" }),
        },
        Probe {
            command: "get_recommendations",
            args: json!({ "scanId": nil }),
        },
        Probe {
            command: "scan_summary",
            args: json!({ "scanId": nil }),
        },
        // `store.get` is the first line, so the unknown scan stops it before any
        // executor gate runs. Nothing is approved and the bin is not confirmed.
        Probe {
            command: "execute",
            args: json!({
                "scanId": nil,
                "approved": [],
                "confirmEmptyRecycleBin": false,
            }),
        },
        Probe {
            command: "get_settings",
            args: json!({}),
        },
        // The `null` is a placeholder: the dispatch loop substitutes whatever
        // `get_settings` just returned, so a new field on `AppSettings` cannot
        // silently turn this probe into an `invalid args` no-op.
        Probe {
            command: "set_settings",
            args: json!({ "settingsIn": null }),
        },
        Probe {
            command: "quarantine_list",
            args: json!({}),
        },
        Probe {
            command: "quarantine_batch_items",
            args: json!({ "batchId": nil }),
        },
        Probe {
            command: "quarantine_stats",
            args: json!({}),
        },
        Probe {
            command: "quarantine_restore",
            args: json!({ "batchId": nil }),
        },
        Probe {
            command: "quarantine_restore_item",
            args: json!({ "itemId": nil }),
        },
        Probe {
            command: "quarantine_purge",
            args: json!({}),
        },
        // Unconfirmed: refused before anything is touched.
        Probe {
            command: "quarantine_purge_items",
            args: json!({ "itemIds": [nil], "confirmed": false }),
        },
        // Armed, observed, then cancelled. Safe because `manage_state` is asked
        // for a dry run, so the timer holds a controller that only logs — and
        // no ticker is spawned here in any case.
        Probe {
            command: "shutdown_schedule",
            args: json!({ "mode": { "mode": "in", "minutes": 1 }, "action": "shutdown" }),
        },
        Probe {
            command: "shutdown_status",
            args: json!({}),
        },
        Probe {
            command: "shutdown_cancel",
            args: json!({}),
        },
        Probe {
            command: "take_launch_route",
            args: json!({}),
        },
        // Update reminder: off by default, so `run` returns state without a request;
        // `open` has no stored URL and `install` refuses unless effects are armed.
        Probe {
            command: "update_check_state",
            args: json!({}),
        },
        Probe {
            command: "update_check_run",
            args: json!({}),
        },
        Probe {
            command: "update_check_set_enabled",
            args: json!({ "enabled": false }),
        },
        Probe {
            command: "update_check_snooze",
            args: json!({}),
        },
        Probe {
            command: "update_check_skip",
            args: json!({}),
        },
        Probe {
            command: "update_check_open",
            args: json!({}),
        },
        Probe {
            command: "update_install",
            args: json!({}),
        },
        // Read-only: the registry is only read.
        Probe {
            command: "restore_point_status",
            args: json!({}),
        },
        // Refused: the real platform is not armed in a test process, so no UAC
        // prompt and no elevated helper can ever come from this probe.
        Probe {
            command: "restore_point_create",
            args: json!({ "description": "wiring probe" }),
        },
        // Refused for the same reason: no settings window opens.
        Probe {
            command: "restore_point_open_settings",
            args: json!({}),
        },
        // Read-only: the real hosts file is only read and parsed.
        Probe {
            command: "hosts_read",
            args: json!({}),
        },
        Probe {
            command: "hosts_preview",
            args: json!({ "text": "127.0.0.1 wiring.probe\n" }),
        },
        // Invalid content is refused before any backup, staging or helper.
        Probe {
            command: "hosts_save",
            args: json!({ "text": "not-an-ip wiring.probe\n" }),
        },
        Probe {
            command: "hosts_backups",
            args: json!({}),
        },
        // An unknown backup name is refused before anything is written.
        Probe {
            command: "hosts_restore",
            args: json!({ "name": "__wiring_probe__" }),
        },
        Probe {
            command: "hosts_reveal_backup",
            args: json!({ "name": "__wiring_probe__" }),
        },
        // Refused: real OS effects are not armed in a test process.
        Probe {
            command: "hosts_flush_dns",
            args: json!({}),
        },
        // Repair kit: the test process is unarmed, so a fake runner answers.
        Probe {
            command: "repair_tools",
            args: json!({}),
        },
        Probe {
            command: "repair_run",
            args: json!({ "tool": "check-health" }),
        },
        Probe {
            command: "repair_cancel",
            args: json!({}),
        },
        // Read-only: lists the machine's sockets.
        Probe {
            command: "network_list",
            args: json!({}),
        },
        // Read-only: lists displays and their current brightness.
        Probe {
            command: "monitor_brightness_list",
            args: json!({}),
        },
        // Refused: unknown display id, and real writes are disarmed in tests.
        Probe {
            command: "monitor_brightness_set",
            args: json!({ "id": "probe-missing-display", "percent": 50 }),
        },
        Probe {
            command: "monitor_contrast_set",
            args: json!({ "id": "probe-missing-display", "percent": 50 }),
        },
        Probe {
            command: "monitor_brightness_capabilities",
            args: json!({ "id": "probe-missing-display" }),
        },
        Probe {
            command: "monitor_brightness_profiles",
            args: json!({}),
        },
        Probe {
            command: "monitor_brightness_profile_save",
            args: json!({ "name": "" }),
        },
        Probe {
            command: "monitor_brightness_profile_apply",
            args: json!({ "id": "probe-missing-profile" }),
        },
        Probe {
            command: "monitor_brightness_profile_undo",
            args: json!({}),
        },
        Probe {
            command: "monitor_brightness_tray_locale",
            args: json!({ "locale": "en" }),
        },
        Probe {
            command: "displays_view",
            args: json!({}),
        },
        // Refused: real display changes are disarmed in tests.
        Probe {
            command: "displays_change",
            args: json!({ "change": { "kind": "topology", "topology": "extend" } }),
        },
        Probe {
            command: "displays_preset_save",
            args: json!({ "name": "" }),
        },
        Probe {
            command: "displays_preset_delete",
            args: json!({ "id": "probe-missing-preset" }),
        },
        // Refused: this build must never open a Windows panel.
        Probe {
            command: "displays_cast",
            args: json!({}),
        },
        Probe {
            command: "notes_list",
            args: json!({}),
        },
        Probe {
            command: "notes_open",
            args: json!({ "id": "probe-missing-note" }),
        },
        Probe {
            command: "notes_trash",
            args: json!({ "id": "probe-missing-note" }),
        },
        Probe {
            command: "notes_restore",
            args: json!({ "id": "probe-missing-note" }),
        },
        Probe {
            command: "notes_delete",
            args: json!({ "id": "probe-missing-note" }),
        },
        Probe {
            command: "note_new",
            args: json!({}),
        },
        // Refused: the main window is not a note.
        Probe {
            command: "note_get",
            args: json!({}),
        },
        Probe {
            command: "note_edit",
            args: json!({ "content": { "text": "probe", "paper": "sage" } }),
        },
        Probe {
            command: "note_close",
            args: json!({}),
        },
        Probe {
            command: "note_trash",
            args: json!({}),
        },
        Probe {
            command: "note_apps",
            args: json!({}),
        },
        Probe {
            command: "note_settings",
            args: json!({}),
        },
        Probe {
            command: "note_style",
            args: json!({ "style": { "font": "Tahoma" } }),
        },
        Probe {
            command: "note_image",
            args: json!({}),
        },
        Probe {
            command: "note_image_set",
            args: json!({ "image": null }),
        },
        Probe {
            command: "note_resize",
            args: json!({ "width": 300, "height": 300 }),
        },
        Probe {
            command: "note_fonts",
            args: json!({}),
        },
        Probe {
            command: "notes_menu_get",
            args: json!({}),
        },
        // Turning it off when it was never on writes nothing.
        Probe {
            command: "notes_menu_set",
            args: json!({ "enabled": false }),
        },
        // Read-only: the backend answers with no adapters while disarmed.
        Probe {
            command: "dns_state",
            args: json!({}),
        },
        // Refused: not elevated in a test, and the real backend is disarmed.
        Probe {
            command: "dns_apply",
            args: json!({ "index": 4_294_967_295u32, "preset": "cloudflare" }),
        },
        // Refused: nothing is recorded for this adapter.
        Probe {
            command: "dns_revert",
            args: json!({ "index": 4_294_967_295u32 }),
        },
        // Read-only: HKCU and HKLM environment values are only read.
        Probe {
            command: "env_vars_list",
            args: json!({}),
        },
        // A system-scope change is refused before any registry call.
        Probe {
            command: "env_vars_preview",
            args: json!({ "change": { "name": "__WIRING_PROBE__", "scope": "system",
                "new": { "value": "x", "expand": false }, "expected": null } }),
        },
        Probe {
            command: "env_vars_apply",
            args: json!({ "change": { "name": "__WIRING_PROBE__", "scope": "system",
                "new": { "value": "x", "expand": false }, "expected": null } }),
        },
        // No undo record exists for it, so `undo` refuses before the registry.
        Probe {
            command: "env_vars_undo",
            args: json!({ "name": "__WIRING_PROBE__" }),
        },
        // Read-only: checks which System32 files exist.
        Probe {
            command: "legacy_panels_list",
            args: json!({}),
        },
        // An unknown id is refused before the launcher is reached, and the
        // real launcher is disarmed in this process anyway.
        Probe {
            command: "legacy_panels_open",
            args: json!({ "id": "__wiring_probe__" }),
        },
        // Read-only: enumerates the Uninstall and Appx registry keys.
        Probe {
            command: "apps_list",
            args: json!({}),
        },
        // An id nothing listed is refused before any file is opened.
        Probe {
            command: "apps_signer",
            args: json!({ "id": "__wiring_probe__" }),
        },
        // The real launcher is disarmed in a test process.
        Probe {
            command: "apps_open_settings",
            args: json!({}),
        },
        // `manage_state` is asked for a dry run, so the engine holds a
        // recorder: started, observed, stopped, never touching the OS.
        Probe {
            command: "keep_awake_start",
            args: json!({ "minutes": 1, "display": false }),
        },
        Probe {
            command: "keep_awake_status",
            args: json!({}),
        },
        Probe {
            command: "keep_awake_stop",
            args: json!({}),
        },
        Probe {
            command: "autostart_get",
            args: json!({}),
        },
        // Turning it off when it was never on reads the key and writes nothing.
        Probe {
            command: "autostart_set",
            args: json!({ "enabled": false }),
        },
        Probe {
            command: "taskbar_style_get",
            args: json!({}),
        },
        Probe {
            command: "taskbar_style_set",
            args: json!({ "options": { "enabled": true, "mode": "acrylic" } }),
        },
        // Read-only: asks the Restart Manager about an empty temp folder.
        Probe {
            command: "unlocker_query",
            args: json!({ "paths": [&root] }),
        },
        // Closes nothing: PID 0 never matches a running process, and the real
        // `RmShutdown` refuses in any build `run()` did not arm.
        Probe {
            command: "unlocker_request_close",
            args: json!({ "pid": 0, "startTime": "0" }),
        },
        // Read-only: asks Windows about this process's own token.
        Probe {
            command: "elevation_status",
            args: json!({}),
        },
        // Refused: real OS effects are not armed, so no UAC prompt appears.
        Probe {
            command: "restart_as_admin",
            args: json!({ "module": "startup" }),
        },
        Probe {
            command: "scheduled_scan_get",
            args: json!({}),
        },
        Probe {
            command: "scheduled_scan_set",
            args: json!({
                "settings": {
                    "frequency": { "kind": "off" },
                    "hour": 3,
                    "minute": 0,
                    "autoQuarantine": false
                }
            }),
        },
        // Off in a fresh database, so this answers `null` without scanning.
        Probe {
            command: "scheduled_scan_run_due",
            args: json!({}),
        },
    ]
}

/* -------------------------------------------------------------------------
 * The wiring test
 * ---------------------------------------------------------------------- */

/// Build the app the way `run()` does and invoke every registered command.
#[test]
fn every_registered_command_resolves_its_state() {
    let sandbox = tempfile::tempdir().expect("tempdir");

    let app = mock_builder()
        .invoke_handler(winknife_lib::invoke_handler())
        .build(mock_context(noop_assets()))
        .expect("the mock app must build");

    // The composition root, verbatim. `None` for the resource directory makes
    // `rules_dir` fall back to the repository's `rules/`, which is what a dev
    // build does; `true` for the dry run keeps the power controller off the
    // machine.
    winknife_lib::manage_state(app.handle(), sandbox.path(), None, true)
        .expect("the app's own startup wiring must succeed");

    // The tray menu, the tick loop and the window-geometry listener reach the
    // database on an `AppHandle` rather than through IPC, so no probe below can
    // cover them. They share one accessor; this checks that it resolves. Two of
    // those four call sites used to spell the type `Database` and silently got
    // `None`, which is how the tray's "Cancel timer" came to refuse outright.
    assert!(
        winknife_lib::managed_database(app.handle()).is_some(),
        "`managed_database` must resolve against what `manage_state` registered"
    );

    let webview = WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("mock webview");

    let mut settings_payload = json!(null);
    let mut failures: Vec<String> = Vec::new();

    for probe in probes(sandbox.path()) {
        let args = if probe.command == "set_settings" {
            json!({ "settingsIn": settings_payload })
        } else {
            probe.args.clone()
        };

        let rendered = match dispatch(&webview, probe.command, args) {
            Ok(body) => {
                if probe.command == "get_settings" {
                    settings_payload = body.clone();
                }
                format!("ok: {body}")
            }
            Err(error) => format!("err: {error}"),
        };

        if rendered.contains(STATE_NOT_MANAGED) {
            failures.push(format!("{}: {rendered}", probe.command));
        } else if rendered.contains(INVALID_ARGS) {
            failures.push(format!(
                "{}: the probe's arguments are wrong, so it never reached the state \
                 lookup and proves nothing -- {rendered}",
                probe.command
            ));
        } else {
            // Printed rather than asserted on: most of these are expected
            // refusals, and pinning them would turn this into a behaviour test.
            println!("[wiring] {:<24} {rendered}", probe.command);
        }
    }

    assert!(
        failures.is_empty(),
        "{} of {} commands never reached their own body.\n\
         Every `State<'_, T>` parameter in `commands.rs` must name the exact type \
         `manage_state` passes to `app.manage`; Tauri matches them by `TypeId`, so \
         `Arc<Database>` and `Database` are different keys.\n\n{}",
        failures.len(),
        probes(sandbox.path()).len(),
        failures.join("\n"),
    );
}

/// Send one command through the real IPC path.
fn dispatch(
    webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    command: &str,
    args: serde_json::Value,
) -> Result<serde_json::Value, serde_json::Value> {
    let request = InvokeRequest {
        cmd: command.to_owned(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: if cfg!(any(windows, target_os = "android")) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        }
        .parse()
        .expect("the IPC origin must parse"),
        body: InvokeBody::Json(args),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    };

    tauri::test::get_ipc_response(webview, request).map(|body| {
        body.deserialize::<serde_json::Value>()
            .unwrap_or(serde_json::Value::Null)
    })
}

/* -------------------------------------------------------------------------
 * Keeping the three lists in step
 * ---------------------------------------------------------------------- */

/// `commands.rs`, read as text at compile time.
const COMMANDS_SOURCE: &str = include_str!("../src/commands.rs");

/// `lib.rs`, likewise — the `generate_handler!` list is a macro invocation and
/// there is no way to enumerate it at runtime.
const LIB_SOURCE: &str = include_str!("../src/lib.rs");

/// Every `#[tauri::command]` function in `commands.rs`.
fn declared_commands() -> BTreeSet<String> {
    let mut lines = COMMANDS_SOURCE.lines().peekable();
    let mut found = BTreeSet::new();
    while let Some(line) = lines.next() {
        // Exact match, so the module doc comment that quotes the attribute is
        // not mistaken for one.
        if !matches!(
            line.trim(),
            "#[tauri::command]" | "#[tauri::command(async)]"
        ) {
            continue;
        }
        let Some(signature) = lines.peek() else {
            continue;
        };
        let name = signature
            .trim()
            .strip_prefix("pub ")
            .map(|rest| rest.strip_prefix("async ").unwrap_or(rest))
            .and_then(|rest| rest.strip_prefix("fn "))
            .map(|rest| {
                rest.split(|c: char| !c.is_alphanumeric() && c != '_')
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            });
        assert!(
            name.as_deref().is_some_and(|name| !name.is_empty()),
            "a `#[tauri::command]` is not followed by a `pub fn`: {signature}"
        );
        found.insert(name.unwrap_or_default());
    }
    found
}

/// Every command in `invoke_handler`'s `generate_handler!` list.
fn registered_commands() -> BTreeSet<String> {
    let start = LIB_SOURCE
        .find("tauri::generate_handler![")
        .expect("`invoke_handler` must still use `generate_handler!`");
    let list = &LIB_SOURCE[start..];
    let end = list.find(']').expect("the handler list must be closed");

    list[..end]
        .lines()
        .filter_map(|line| line.trim().strip_prefix("commands::"))
        .map(|entry| entry.trim_end_matches(',').to_owned())
        .collect()
}

/// A command nobody registered is a button that does nothing.
#[test]
fn every_declared_command_is_registered() {
    let declared = declared_commands();
    let registered = registered_commands();

    assert!(!declared.is_empty(), "the source scan found no commands");
    assert_eq!(
        declared,
        registered,
        "\ndeclared but never registered (the UI cannot call these): {:?}\
         \nregistered but not declared here: {:?}",
        declared.difference(&registered).collect::<Vec<_>>(),
        registered.difference(&declared).collect::<Vec<_>>(),
    );
}

/// A command with no probe is a command this file does not actually test.
#[test]
fn every_registered_command_has_a_probe() {
    let registered = registered_commands();
    let probed: BTreeSet<String> = probes(Path::new("."))
        .into_iter()
        .map(|probe| probe.command.to_owned())
        .collect();

    assert_eq!(
        registered,
        probed,
        "\nregistered but not probed -- add an entry to `probes()` with arguments \
         that reach its `State` parameters: {:?}\
         \nprobed but no longer registered: {:?}",
        registered.difference(&probed).collect::<Vec<_>>(),
        probed.difference(&registered).collect::<Vec<_>>(),
    );
}
