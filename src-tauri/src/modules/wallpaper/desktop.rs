//! Main-thread lifecycle for the single wallpaper WebView.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::webview::{NewWindowResponse, PageLoadEvent, PlatformWebview};
use tauri::{AppHandle, Manager, Runtime, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2NavigationCompletedEventArgs2, ICoreWebView2_18, ICoreWebView2_22,
    ICoreWebView2_4, COREWEBVIEW2_PERMISSION_STATE_DENY,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
};
use webview2_com::{
    take_pwstr, DownloadStartingEventHandler, LaunchingExternalUriSchemeEventHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler, PermissionRequestedEventHandler,
    ProcessFailedEventHandler, WebResourceRequestedEventHandler,
};
use windows::core::{w, Interface, BOOL, PWSTR};

use crate::core::platform::wallpaper::{
    place_virtual_desktop, DesktopParent, Notifications, Rect, SystemWallpaper, WallpaperPlatform,
};

use super::{Configuration, Layout, HOST, LABEL};

const ORIGIN: &str = "https://winknife-wp.localhost";

#[derive(Default)]
struct DisplayState {
    parent: Option<DesktopParent>,
    notifications: Option<Notifications>,
    generations: (u32, u32),
    dpi: u32,
    offsets: Vec<Rect>,
    navigation: Arc<Mutex<Navigation>>,
    process_failed: Arc<AtomicBool>,
    /// Per monitor, in the order of `offsets`.
    paused: Arc<Mutex<Vec<bool>>>,
    browser_retry: Option<Instant>,
    isolated: bool,
}

#[derive(Default)]
struct Navigation {
    loaded: Option<Url>,
    pending: Option<(Url, Option<u64>, Instant)>,
}

pub(crate) struct Engine {
    platform: Box<dyn WallpaperPlatform>,
    permitted: bool,
    enabled: AtomicBool,
    needs_tick: AtomicBool,
    queued: AtomicBool,
    display: Mutex<DisplayState>,
    /// Reloaded only after a change, so the one-second tick on the main thread
    /// never waits for a long database write.
    config: Mutex<Configuration>,
}

impl Engine {
    pub(crate) fn new(config: &Configuration, permitted: bool) -> Self {
        Self {
            platform: Box::new(SystemWallpaper),
            permitted,
            enabled: AtomicBool::new(permitted && config.preferences.enabled),
            needs_tick: AtomicBool::new(false),
            queued: AtomicBool::new(false),
            display: Mutex::new(DisplayState::default()),
            config: Mutex::new(config.clone()),
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub(crate) fn refresh<R: Runtime>(app: &AppHandle<R>) {
        if let Some(engine) = app.try_state::<Self>() {
            engine.needs_tick.store(true, Ordering::Release);
            Self::schedule(app);
        }
    }

    // Shared with the existing one-second tray ticker. One pending UI callback at most.
    pub(crate) fn schedule<R: Runtime>(app: &AppHandle<R>) {
        let Some(engine) = app.try_state::<Self>() else { return };
        if (!engine.enabled() && !engine.needs_tick.load(Ordering::Acquire))
            || engine.queued.swap(true, Ordering::AcqRel)
        {
            return;
        }
        let handle = app.clone();
        if let Err(err) = app.run_on_main_thread(move || {
            let Some(engine) = handle.try_state::<Self>() else { return };
            let changed = engine.needs_tick.swap(false, Ordering::AcqRel);
            if let Err(err) = engine.sync(&handle, changed) {
                tracing::warn!(error = %err, "wallpaper: desktop update failed");
            }
            engine.queued.store(false, Ordering::Release);
        }) {
            engine.queued.store(false, Ordering::Release);
            tracing::warn!(error = %err, "wallpaper: could not schedule desktop update");
        }
    }

    fn sync<R: Runtime>(&self, app: &AppHandle<R>, changed: bool) -> Result<(), Box<dyn std::error::Error>> {
        let mut config = self.config.lock().map_err(|_| "wallpaper configuration is poisoned")?;
        if changed {
            let Some(db) = crate::managed_database(app) else { return Ok(()) };
            *config = super::load(&db).inspect_err(|_| {
                // Not lost: the next tick reads it again.
                self.needs_tick.store(true, Ordering::Release);
            })?;
        }
        let enabled = self.permitted && config.preferences.enabled;
        self.enabled.store(enabled, Ordering::Release);
        if !enabled {
            drop(config);
            self.stop(app);
            return Ok(());
        }
        let mut display = self.display.lock().map_err(|_| "wallpaper display state is poisoned")?;
        if display.notifications.is_none() {
            let listener = crate::listener::hwnd(app).ok_or("notification window unavailable")?;
            display.notifications = Some(self.platform.subscribe(listener)?);
        }
        let generations = self.platform.generations();
        let window = app.get_webview_window(LABEL);
        if let Some(existing) = &window {
            let failed = display.process_failed.load(Ordering::Acquire);
            if failed || !display.isolated || !self.platform.alive(existing.hwnd()?, None) {
                existing.destroy()?;
                display.parent = None;
                display.isolated = false;
                if failed {
                    display.browser_retry = Some(Instant::now() + Duration::from_secs(5));
                }
                return Ok(());
            }
        }
        let window = match window {
            Some(window) => window,
            None => {
                if display.browser_retry.is_some_and(|retry| Instant::now() < retry) {
                    return Ok(());
                }
                display.parent = None;
                display.navigation = Arc::default();
                display.process_failed = Arc::default();
                display.browser_retry = Some(Instant::now() + Duration::from_secs(5));
                let window = build_window(app, &display)?;
                display.isolated = true;
                display.browser_retry = None;
                window
            }
        };

        let hwnd = window.hwnd()?;
        let needs_parent = display.parent.is_none()
            || generations.1 != display.generations.1
            || !self.platform.alive(hwnd, display.parent);
        let dpi = self.platform.dpi(hwnd);
        if needs_parent || generations != display.generations || dpi != display.dpi {
            let parent = if needs_parent {
                self.platform.find_parent()?
            } else {
                display.parent.ok_or("Explorer desktop parent unavailable")?
            };
            let offsets = place_virtual_desktop(&*self.platform, hwnd, parent)?;
            display.dpi = self.platform.dpi(hwnd);
            display.parent = Some(parent);
            display.generations = generations;
            display.offsets = offsets;
            *display.navigation.lock().map_err(|_| "wallpaper navigation state is poisoned")? =
                Navigation::default();
        }

        let paused = if self.platform.pause_signals().should_pause(config.preferences.pause_on_battery) {
            vec![true; display.offsets.len()]
        } else {
            let spanning = config.selected().is_some_and(|pack| pack.layout == Layout::VirtualDesktop);
            self.platform.covered(spanning)
        };
        let next = page_url(&config, &display.offsets)?;
        let should_navigate = {
            let mut navigation = display.navigation.lock()
                .map_err(|_| "wallpaper navigation state is poisoned")?;
            let now = Instant::now();
            let waiting = navigation.pending.as_ref().is_some_and(|(url, _, retry)| {
                url == &next && now < *retry
            });
            if navigation.loaded.as_ref() == Some(&next) || waiting {
                false
            } else {
                navigation.loaded = None;
                navigation.pending = Some((next.clone(), None, now + Duration::from_secs(5)));
                true
            }
        };
        let mut shown = display.paused.lock().map_err(|_| "wallpaper playback state is poisoned")?;
        if should_navigate {
            *shown = paused;
            drop(shown);
            window.navigate(next)?;
        } else if paused != *shown {
            emit_pause(&window, &paused)?;
            *shown = paused;
        }
        Ok(())
    }

    pub(crate) fn stop<R: Runtime>(&self, app: &AppHandle<R>) {
        self.enabled.store(false, Ordering::Release);
        if let Some(window) = app.get_webview_window(LABEL) {
            if let Err(err) = window.hide() {
                tracing::warn!(error = %err, "wallpaper: hiding the desktop window failed");
            }
            if let Err(err) = window.destroy() {
                tracing::warn!(error = %err, "wallpaper: closing the desktop window failed");
                self.needs_tick.store(true, Ordering::Release);
            }
        }
        if let Ok(mut display) = self.display.lock() {
            if let Some(notifications) = display.notifications.take() {
                self.platform.unsubscribe(notifications);
            }
            *display = DisplayState::default();
        }
    }
}

fn is_origin(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("winknife-wp.localhost")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

fn build_window<R: Runtime>(
    app: &AppHandle<R>,
    display: &DisplayState,
) -> Result<WebviewWindow<R>, Box<dyn std::error::Error>> {
    let paused = Arc::clone(&display.paused);
    let blank = Url::parse("about:blank").map_err(tauri::Error::InvalidUrl)?;
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(blank))
        .visible(false)
        .decorations(false)
        // Undecorated windows keep an invisible resize border with the shadow on.
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .devtools(false)
        .use_https_scheme(true)
        .additional_browser_args(crate::BROWSER_ARGS)
        .initialization_script_for_all_frames(include_str!("../../../wallpapers/playback.js"))
        .on_navigation(|url| url.as_str() == "about:blank" || is_origin(url))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_page_load(move |window, payload| {
            if payload.event() == PageLoadEvent::Finished && is_origin(payload.url()) {
                let paused = paused.lock().map(|paused| paused.clone()).unwrap_or_default();
                if let Err(err) = emit_pause(&window, &paused) {
                    tracing::warn!(error = %err, "wallpaper: initial playback state failed");
                }
            }
        })
        .build()?;
    let secured = (|| -> Result<(), Box<dyn std::error::Error>> {
        window.set_zoom(1.0)?;
        let isolated = Arc::new(AtomicBool::new(false));
        let ready = Arc::clone(&isolated);
        // This dispatcher runs inline on the main thread in the Windows runtime.
        let navigation = Arc::clone(&display.navigation);
        let process_failed = Arc::clone(&display.process_failed);
        window.with_webview(move |view| match isolate(view, navigation, process_failed) {
            Ok(()) => ready.store(true, Ordering::Release),
            Err(err) => tracing::error!(error = %err, "wallpaper: browser isolation failed"),
        })?;
        if !isolated.load(Ordering::Acquire) {
            return Err("wallpaper browser isolation is unavailable".into());
        }
        Ok(())
    })();
    if let Err(err) = secured {
        if let Err(close_error) = window.destroy() {
            tracing::warn!(error = %close_error, "wallpaper: closing the blank window failed");
        }
        return Err(err);
    }
    Ok(window)
}

fn isolate(
    view: PlatformWebview,
    navigation: Arc<Mutex<Navigation>>,
    process_failed: Arc<AtomicBool>,
) -> windows::core::Result<()> {
    unsafe {
        let controller = view.controller();
        let webview = controller.CoreWebView2()?;
        let settings = webview.Settings()?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetIsBuiltInErrorPageEnabled(false)?;

        let environment = view.environment();
        let blocked = environment.CreateWebResourceResponse(None, 403, w!("Forbidden"), w!(""))?;
        let mut token = 0;
        webview.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                process_failed.store(true, Ordering::Release);
                Ok(())
            })),
            &mut token,
        )?;
        let starting = Arc::clone(&navigation);
        webview.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let (Some(args), Ok(mut navigation)) = (args, starting.lock()) {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let uri = take_pwstr(uri);
                    navigation.loaded = None;
                    let pending = navigation
                        .pending
                        .as_mut()
                        .filter(|(url, _, _)| uri == url.as_str());
                    if let Some((_, id, _)) = pending {
                        let mut current = 0;
                        args.NavigationId(&mut current)?;
                        *id = Some(current);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        webview.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                if let (Some(args), Ok(mut navigation)) = (args, navigation.lock()) {
                    let mut current = 0;
                    args.NavigationId(&mut current)?;
                    let mut success = BOOL::default();
                    args.IsSuccess(&mut success)?;
                    let mut status = 0;
                    if let Ok(args) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                        args.HttpStatusCode(&mut status)?;
                    }
                    if success.as_bool() && status < 400
                        && navigation.pending.as_ref().and_then(|(_, id, _)| *id) == Some(current)
                    {
                        navigation.loaded = navigation.pending.take().map(|(url, _, _)| url);
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        webview.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let uri = take_pwstr(uri);
                    let allowed = uri == "about:blank"
                        || Url::parse(&uri).is_ok_and(|url| is_origin(&url));
                    if !allowed {
                        args.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        webview.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        webview.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Request()?.Uri(&mut uri)?;
                    let uri = take_pwstr(uri);
                    let allowed = Url::parse(&uri).is_ok_and(|url| {
                        is_origin(&url) || matches!(url.scheme(), "blob" | "data")
                    });
                    if !allowed {
                        args.SetResponse(&blocked)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        // Include iframe requests as well as requests from the outer document.
        webview.cast::<ICoreWebView2_22>()?.AddWebResourceRequestedFilterWithRequestSourceKinds(
            w!("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )?;
        webview.cast::<ICoreWebView2_18>()?.add_LaunchingExternalUriScheme(
            &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        webview.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                    args.SetCancel(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

fn page_url(config: &Configuration, monitors: &[Rect]) -> Result<Url, Box<dyn std::error::Error>> {
    let pack = config.selected().ok_or("no wallpaper package selected")?;
    let mut url = Url::parse(ORIGIN)?;
    match pack.layout {
        Layout::VirtualDesktop => url.set_path(&format!("/packs/{}/index.html", pack.id)),
        Layout::PerMonitor => {
            url.set_path(HOST);
            url.query_pairs_mut().append_pair("package", &pack.id);
        }
    }
    url.query_pairs_mut()
        .append_pair("fps", &config.preferences.fps.to_string())
        .append_pair("monitors", &serde_json::to_string(monitors)?);
    Ok(url)
}

/// Tell the page which monitors are hidden. Packages that span the desktop
/// only see "pause" once every monitor is; the per-monitor host reads `detail`.
fn emit_pause<R: Runtime>(window: &WebviewWindow<R>, paused: &[bool]) -> tauri::Result<()> {
    window.eval(pause_script(paused))
}

fn pause_script(paused: &[bool]) -> String {
    let event = if !paused.is_empty() && paused.iter().all(|paused| *paused) {
        "winknife:pause"
    } else {
        "winknife:resume"
    };
    format!("window.dispatchEvent(new CustomEvent('{event}', {{ detail: {paused:?} }}));")
}

#[cfg(test)]
mod tests {
    use super::pause_script;

    #[test]
    fn spanning_packages_pause_only_when_every_monitor_is_hidden() {
        assert_eq!(
            pause_script(&[true, false]),
            "window.dispatchEvent(new CustomEvent('winknife:resume', { detail: [true, false] }));"
        );
        assert!(pause_script(&[true, true]).contains("winknife:pause"));
        assert!(pause_script(&[]).contains("winknife:resume"));
    }
}
