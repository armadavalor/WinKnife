//! Live wallpaper settings, local package import and the offline asset protocol.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::http::{Request, Response};
use tauri::{Manager, Runtime};

use crate::core::busy::Operation;
use crate::core::db::Database;
use crate::core::error::{CoreError, Result};
use crate::core::platform::pinned;
#[cfg(windows)]
use crate::core::platform::wallpaper::publish_directory;
use crate::core::quarantine::Quarantine;
use crate::core::module::{ModuleCapabilities, ModuleCategory, ModuleManifest, ToolModule};
use crate::core::settings;

#[cfg(windows)]
pub(crate) mod desktop;

const ID: &str = "wallpaper";
const PILOT: &str = "pilot";
const HOST: &str = "/host.html";
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_FILES: usize = 2_000;
const MAX_DIRECTORIES: usize = 2_000;
const MAX_THUMBNAIL_BYTES: u64 = 1024 * 1024;
const CSP: &str = "default-src 'self' blob: data:; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; connect-src 'self' blob: data:; img-src 'self' blob: data:; object-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'self'; worker-src 'self' blob:; sandbox allow-scripts allow-same-origin";

/// Label shared by the asset protocol and desktop window.
pub(crate) const LABEL: &str = "wallpaper";

/// Viewport strategy declared by the pack.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    VirtualDesktop,
    PerMonitor,
}

/// A registered package and its display name.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Package {
    pub id: String,
    pub name: String,
    pub layout: Layout,
}

#[derive(Deserialize)]
struct Manifest {
    name: String,
    version: serde_json::Value,
    layout: Layout,
}

/// Saved preferences, independent of the imported packages.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub enabled: bool,
    pub package_id: String,
    pub fps: u8,
    pub pause_on_battery: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: false,
            package_id: PILOT.to_owned(),
            fps: 30,
            pause_on_battery: true,
        }
    }
}

/// Preferences and the package list exposed to the page.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Configuration {
    pub preferences: Preferences,
    pub packages: Vec<Package>,
}

impl Default for Configuration {
    fn default() -> Self {
        Self {
            preferences: Preferences::default(),
            packages: vec![Package {
                id: PILOT.to_owned(),
                name: "Kızıl Yelken".to_owned(),
                layout: Layout::VirtualDesktop,
            }],
        }
    }
}

impl Configuration {
    pub(crate) fn selected(&self) -> Option<&Package> {
        self.packages
            .iter()
            .find(|package| package.id == self.preferences.package_id)
    }
}

/// Return stored settings or the disabled defaults.
pub fn load(db: &Database) -> Result<Configuration> {
    db.with(|conn| Ok(settings::get_module(conn, ID)?.unwrap_or_default()))
}

/// Update the preferences without overwriting a concurrently imported pack.
pub fn save(db: &Database, preferences: Preferences) -> Result<Configuration> {
    update(db, |config| {
        if !matches!(preferences.fps, 15 | 20 | 30)
            || !config.packages.iter().any(|pack| pack.id == preferences.package_id)
        {
            return Err(invalid("Invalid wallpaper preferences.").into());
        }
        config.preferences = preferences;
        Ok(())
    })
}

/// Import a private copy and list it after copying finishes.
pub fn import(
    db: &Database,
    quarantine: &Quarantine,
    base: &Path,
    source: &Path,
) -> Result<Configuration> {
    let source = pin_directories(source, None)?;
    let (name, layout) = validate_pack(&source.path, &source.path)?;
    let slug: String = name
        .chars()
        .filter_map(|ch| match ch {
            'A'..='Z' => Some(ch.to_ascii_lowercase()),
            'a'..='z' | '0'..='9' | '-' => Some(ch),
            ' ' => Some('-'),
            _ => None,
        })
        .take(40)
        .collect();
    let id = format!("{}-{}", slug.trim_matches('-'), uuid::Uuid::new_v4());
    let library = pin_directories(&base.join("wallpapers"), Some(&source.path))?;
    if library.path.starts_with(&source.path) || source.path.starts_with(&library.path) {
        return Err(invalid("The package must be outside WinKnife's wallpaper library.").into());
    }

    let _busy = quarantine.begin(Operation::Clean)?;
    let staging = library.path.join(format!(".import-{id}"));
    let destination = library.path.join(&id);
    fs::create_dir(&staging)?;
    let mut cleanup = &staging;
    let result = (|| {
        let stage = pin_directories(&staging, None)?;
        copy_tree(&source.path, &stage.path)?;
        if validate_pack(&stage.path, &source.path)? != (name.clone(), layout) {
            return Err(invalid("The wallpaper manifest changed during import.").into());
        }
        drop(stage);
        publish_directory(&staging, &destination)?;
        cleanup = &destination;
        update(db, |config| {
            config.packages.push(Package { id, name, layout });
            Ok(())
        })
    })();
    if let Err(err) = &result {
        if let Err(cleanup_err) = quarantine.take(db, quarantine.start_batch(), cleanup) {
            return Err(CoreError::Quarantine(format!(
                "{err} Could not quarantine the incomplete import at {}: {cleanup_err}",
                cleanup.display()
            )));
        }
    }
    result
}

/// Unlist an imported copy and fall back to the pilot if it was selected.
pub fn unlist(db: &Database, id: &str) -> Result<Configuration> {
    update(db, |config| {
        if id == PILOT {
            return Err(invalid("The built-in wallpaper cannot be removed.").into());
        }
        config.packages.retain(|package| package.id != id);
        if config.preferences.package_id == id {
            config.preferences.package_id = PILOT.to_owned();
        }
        Ok(())
    })
}

/// Let the user choose how a package covers several monitors; the value from
/// its manifest is only the starting point.
pub fn set_layout(db: &Database, id: &str, layout: Layout) -> Result<Configuration> {
    update(db, |config| {
        let package = config
            .packages
            .iter_mut()
            .find(|package| package.id == id)
            .ok_or_else(|| invalid("Unknown wallpaper package."))?;
        package.layout = layout;
        Ok(())
    })
}

fn update(
    db: &Database,
    change: impl FnOnce(&mut Configuration) -> Result<()>,
) -> Result<Configuration> {
    db.with(|conn| {
        let mut config = settings::get_module(conn, ID)?.unwrap_or_default();
        change(&mut config)?;
        settings::set_module(conn, ID, &config)?;
        Ok(config)
    })
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn validate_pack(root: &Path, name_path: &Path) -> io::Result<(String, Layout)> {
    resolve_asset(root, "index.html")?;
    match resolve_asset(root, "wallpaper.json") {
        Ok(file) => {
            let manifest: Manifest = serde_json::from_slice(&read_asset(file)?)?;
            if manifest.name.trim().is_empty()
                || !(manifest.version.is_number()
                    || manifest.version.as_str().is_some_and(|value| !value.trim().is_empty()))
            {
                return Err(invalid("The wallpaper manifest needs a name and version."));
            }
            Ok((manifest.name, manifest.layout))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            let name = name_path.file_name().and_then(|name| name.to_str())
                .ok_or_else(|| invalid("The wallpaper folder needs a name."))?;
            Ok((name.to_owned(), Layout::PerMonitor))
        }
        Err(err) => Err(err),
    }
}

struct PinnedDirectories {
    path: PathBuf,
    handles: Vec<fs::File>,
}

#[cfg(windows)]
#[allow(clippy::disallowed_methods)]
fn open_directory(path: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };

    fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
}

#[cfg(not(windows))]
fn open_directory(path: &Path) -> io::Result<fs::File> {
    if fs::symlink_metadata(path)?.is_symlink() {
        return Err(invalid("Wallpaper folders cannot be links."));
    }
    fs::File::open(path)
}

fn pin_directories(path: &Path, create_outside: Option<&Path>) -> io::Result<PinnedDirectories> {
    use std::path::Component;

    #[cfg(windows)]
    crate::core::platform::wallpaper::check_local_source(path)?;
    if !path.is_absolute() {
        return Err(invalid("The wallpaper folder must be absolute."));
    }
    let mut current = PathBuf::new();
    let mut handles: Vec<fs::File> = Vec::new();
    for part in path.components() {
        current.push(part.as_os_str());
        match part {
            Component::Prefix(_) => continue,
            Component::RootDir => {}
            Component::Normal(name) if name.to_str().is_some_and(valid_component) => {}
            _ => return Err(invalid("Invalid wallpaper directory path.")),
        }
        let handle = match open_directory(&current) {
            Err(err) if err.kind() == io::ErrorKind::NotFound && create_outside.is_some() => {
                let parent = handles.last().ok_or(err)?;
                let resolved = pinned::final_path(parent)?;
                let parent = resolved.as_deref().or_else(|| current.parent())
                    .ok_or_else(|| invalid("Missing wallpaper library parent."))?;
                if create_outside.is_some_and(|source| parent.starts_with(source)) {
                    return Err(invalid("The package must be outside WinKnife's wallpaper library."));
                }
                match fs::create_dir(&current) {
                    Ok(()) => {}
                    Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(err) => return Err(err),
                }
                open_directory(&current)?
            }
            result => result?,
        };
        if pinned::is_reparse_point(&handle)? || !handle.metadata()?.is_dir() {
            return Err(invalid("The wallpaper folder is not a plain directory."));
        }
        if let Some(parent) = handles.last() {
            check_parent(&handle, parent)?;
        }
        handles.push(handle);
    }
    let handle = handles.last().ok_or_else(|| invalid("Missing wallpaper directory."))?;
    let path = pinned::final_path(handle)?.unwrap_or(current);
    Ok(PinnedDirectories { path, handles })
}

fn check_parent(child: &fs::File, parent: &fs::File) -> io::Result<()> {
    let paths = pinned::final_path(child)?.zip(pinned::final_path(parent)?);
    if paths.is_some_and(|(child, parent)| child.parent() != Some(parent.as_path())) {
        return Err(invalid("The wallpaper path is outside its directory."));
    }
    Ok(())
}

#[cfg(not(windows))]
#[allow(clippy::disallowed_methods)]
fn publish_directory(from: &Path, to: &Path) -> io::Result<()> {
    // The portable path is used by tests with fresh UUID-named app directories.
    match fs::symlink_metadata(to) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
        Err(err) => Err(err),
        Ok(_) => Err(io::Error::new(io::ErrorKind::AlreadyExists, "Wallpaper package exists.")),
    }
}

fn valid_component(part: &str) -> bool {
    if part.is_empty()
        || part.ends_with(['.', ' '])
        || part.chars().any(|ch| ch.is_control() || "\\/:*?<>|\"".contains(ch))
    {
        return false;
    }
    let stem = part.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !["COM", "LPT"].into_iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.chars().count() == 1 && "0123456789¹²³".contains(suffix)
            })
        })
}

fn resolve_asset(root: &Path, relative: &str) -> io::Result<fs::File> {
    if !relative.split('/').all(valid_component) {
        return Err(invalid("Invalid wallpaper asset path."));
    }
    let target = root.join(relative);
    let parent = target.parent().ok_or_else(|| invalid("Missing asset directory."))?;
    let directories = pin_directories(parent, None)?;
    open_asset(&target, &directories)
}

#[cfg(windows)]
#[allow(clippy::disallowed_methods)]
fn open_file(path: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

    fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
}

#[cfg(not(windows))]
fn open_file(path: &Path) -> io::Result<fs::File> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() {
        return Err(invalid("The wallpaper asset is not a plain file."));
    }
    fs::File::open(path)
}

fn plain_file(info: pinned::StandardInfo) -> bool {
    info.links == 1 && !info.delete_pending
}

fn open_asset(path: &Path, parent: &PinnedDirectories) -> io::Result<fs::File> {
    let file = open_file(path)?;
    if pinned::is_reparse_point(&file)?
        || !file.metadata()?.is_file()
        || !plain_file(pinned::standard_info(&file)?)
    {
        return Err(invalid("Wallpaper assets must be plain files without links."));
    }
    let directory = parent.handles.last().ok_or_else(|| invalid("Missing asset directory."))?;
    check_parent(&file, directory)?;
    Ok(file)
}

fn quota_error() -> io::Error {
    invalid("The wallpaper package exceeds its size or file count limit.")
}

#[derive(Default)]
struct PackageQuota {
    files: usize,
    bytes: u64,
}

impl PackageQuota {
    fn file_budget(&self, size: u64) -> io::Result<u64> {
        let limit = MAX_FILE_BYTES.min(MAX_PACKAGE_BYTES - self.bytes);
        if self.files >= MAX_FILES || size > limit {
            return Err(quota_error());
        }
        Ok(limit)
    }

    fn record(&mut self, bytes: u64) {
        self.files += 1;
        self.bytes += bytes;
    }
}

fn copy_bounded(mut input: impl Read, mut output: impl io::Write, limit: u64) -> io::Result<u64> {
    let copied = io::copy(&mut input.by_ref().take(limit), &mut output)?;
    if input.read(&mut [0])? != 0 {
        return Err(quota_error());
    }
    Ok(copied)
}

fn read_asset(file: fs::File) -> io::Result<Vec<u8>> {
    let size = file.metadata()?.len();
    if size > MAX_FILE_BYTES {
        return Err(quota_error());
    }
    let mut bytes = Vec::with_capacity(size as usize);
    copy_bounded(file, &mut bytes, MAX_FILE_BYTES)?;
    Ok(bytes)
}

fn copy_tree(source: &Path, destination: &Path) -> io::Result<()> {
    let mut pending = vec![(source.to_owned(), destination.to_owned())];
    let mut directories = 0;
    let mut quota = PackageQuota::default();
    while let Some((source, destination)) = pending.pop() {
        let source = pin_directories(&source, None)?;
        let destination = pin_directories(&destination, None)?;
        for entry in fs::read_dir(&source.path)? {
            let entry = entry?;
            let name = entry.file_name();
            if !name.to_str().is_some_and(valid_component) {
                return Err(invalid("The package contains an invalid path or a link."));
            }
            let kind = entry.file_type()?;
            let target = destination.path.join(name);
            if kind.is_dir() {
                directories += 1;
                if directories > MAX_DIRECTORIES {
                    return Err(quota_error());
                }
                fs::create_dir(&target)?;
                pending.push((entry.path(), target));
            } else {
                let input = open_asset(&entry.path(), &source)?;
                let limit = quota.file_budget(input.metadata()?.len())?;
                let output = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(target)?;
                let copied = copy_bounded(input, output, limit)?;
                quota.record(copied);
            }
        }
    }
    Ok(())
}

fn decode_path(path: &str) -> Option<String> {
    let mut output = Vec::new();
    let mut bytes = path.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            output.push(byte);
            continue;
        }
        let hi = (bytes.next()? as char).to_digit(16)?;
        let lo = (bytes.next()? as char).to_digit(16)?;
        let decoded = ((hi << 4) | lo) as u8;
        if matches!(decoded, b'/' | b'\\' | b'%') {
            return None;
        }
        output.push(decoded);
    }
    String::from_utf8(output).ok()
}

fn asset_request(path: &str) -> Option<(&str, String)> {
    let (id, relative) = path.strip_prefix("/packs/")?.split_once('/')?;
    let relative = decode_path(relative)?;
    if !valid_component(id) || !relative.split('/').all(valid_component) {
        return None;
    }
    Some((id, relative))
}

fn mime(path: &Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mp3") => "audio/mpeg",
        Some("ogg") => "audio/ogg",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        _ => "application/octet-stream",
    }
}

/// Serve only the selected package to the dedicated window.
pub(crate) fn protocol<R: Runtime>(
    context: tauri::UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let result = (context.webview_label() == LABEL && request.method() == tauri::http::Method::GET)
        .then(|| asset_response(context.app_handle(), request.uri().path()))
        .flatten();
    use tauri::http::StatusCode;
    let (status, mime, bytes) = result.map_or(
        (StatusCode::NOT_FOUND, "text/plain", Vec::new()),
        |(mime, bytes)| (StatusCode::OK, mime, bytes),
    );
    let mut response = Response::new(bytes);
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert("content-type", tauri::http::HeaderValue::from_static(mime));
    headers.insert("content-security-policy", tauri::http::HeaderValue::from_static(CSP));
    headers.insert("x-content-type-options", tauri::http::HeaderValue::from_static("nosniff"));
    headers.insert("x-dns-prefetch-control", tauri::http::HeaderValue::from_static("off"));
    headers.insert("cache-control", tauri::http::HeaderValue::from_static("no-store"));
    response
}

fn asset_response<R: Runtime>(
    app: &tauri::AppHandle<R>,
    path: &str,
) -> Option<(&'static str, Vec<u8>)> {
    if path == HOST {
        return Some((
            "text/html; charset=utf-8",
            include_bytes!("../../wallpapers/host.html").to_vec(),
        ));
    }
    let (id, relative) = asset_request(path)?;
    let db = crate::managed_database(app)?;
    let config = load(&db).ok()?;
    if config.selected()?.id != id || !config.preferences.enabled {
        return None;
    }
    let file = resolve_asset(&package_root(app, id)?, &relative).ok()?;
    Some((mime(Path::new(&relative)), read_asset(file).ok()?))
}

/// Folder of a listed package: the bundled pilot or the imported copy.
fn package_root<R: Runtime>(app: &tauri::AppHandle<R>, id: &str) -> Option<PathBuf> {
    if id == PILOT {
        return Some(
            app.path().resource_dir().ok().map(|dir| dir.join("wallpapers/pilot"))
                .filter(|dir| dir.is_dir())
                .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("wallpapers/pilot")),
        );
    }
    Some(app.path().app_data_dir().ok()?.join("wallpapers").join(id))
}

/// A package's optional `thumbnail.jpg`, read with the same link and path
/// checks as the asset protocol; missing or over 1 MiB means none.
fn read_thumbnail(root: &Path) -> Option<Vec<u8>> {
    let file = resolve_asset(root, "thumbnail.jpg").ok()?;
    if file.metadata().ok()?.len() > MAX_THUMBNAIL_BYTES {
        return None;
    }
    read_asset(file).ok()
}

/// Preview image of a listed package for the settings page.
///
/// # Errors
/// Returns an error for a package that is not in the list.
pub fn thumbnail<R: Runtime>(app: &tauri::AppHandle<R>, db: &Database, id: &str) -> Result<Option<Vec<u8>>> {
    if !load(db)?.packages.iter().any(|package| package.id == id) {
        return Err(invalid("Unknown wallpaper package.").into());
    }
    Ok(package_root(app, id).and_then(|root| read_thumbnail(&root)))
}

/// Sidebar entry for wallpaper settings.
#[derive(Debug, Default)]
pub struct WallpaperModule;

impl ToolModule for WallpaperModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: ID.to_owned(),
            name: "Live wallpaper".to_owned(),
            description: "Play a local animated wallpaper behind desktop icons.".to_owned(),
            icon: "app-window".to_owned(),
            category: ModuleCategory::System,
            capabilities: ModuleCapabilities { has_settings: true, ..ModuleCapabilities::NONE },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_can_override_a_package_layout() {
        let db = Database::new(crate::core::db::open_in_memory().unwrap());
        let config = set_layout(&db, PILOT, Layout::PerMonitor).unwrap();
        assert_eq!(config.selected().map(|pack| pack.layout), Some(Layout::PerMonitor));
        assert!(set_layout(&db, "missing", Layout::PerMonitor).is_err());
    }

    #[test]
    fn thumbnails_are_optional_small_plain_files() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        assert_eq!(read_thumbnail(dir.path()), None);
        fs::write(dir.path().join("thumbnail.jpg"), b"jpeg")?;
        assert_eq!(read_thumbnail(dir.path()), Some(b"jpeg".to_vec()));
        let oversized = usize::try_from(MAX_THUMBNAIL_BYTES).unwrap_or(usize::MAX) + 1;
        fs::write(dir.path().join("thumbnail.jpg"), vec![0_u8; oversized])?;
        assert_eq!(read_thumbnail(dir.path()), None);
        Ok(())
    }

    #[test]
    fn defaults_are_disabled_with_the_pilot_at_thirty_fps() {
        let config = Configuration::default();
        assert!(!config.preferences.enabled);
        assert!(config.preferences.pause_on_battery);
        assert_eq!(config.preferences.fps, 30);
        assert_eq!(config.selected().map(|pack| pack.layout), Some(Layout::VirtualDesktop));
    }

    #[test]
    fn packages_need_an_index_and_any_manifest_must_be_valid() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(validate_pack(dir.path(), dir.path()).is_err());
        fs::write(dir.path().join("index.html"), b"<!doctype html>")?;
        assert_eq!(validate_pack(dir.path(), dir.path())?.1, Layout::PerMonitor);
        fs::write(dir.path().join("wallpaper.json"), b"{")?;
        assert!(validate_pack(dir.path(), dir.path()).is_err());
        fs::write(dir.path().join("wallpaper.json"), br#"{"name":"Test","version":1}"#)?;
        assert!(validate_pack(dir.path(), dir.path()).is_err());
        fs::write(
            dir.path().join("wallpaper.json"),
            br#"{"name":"Test","version":1,"layout":"virtual-desktop"}"#,
        )?;
        assert_eq!(validate_pack(dir.path(), dir.path())?, ("Test".to_owned(), Layout::VirtualDesktop));
        assert!(resolve_asset(dir.path(), "..\\index.html").is_err());
        Ok(())
    }

    #[test]
    fn manifestless_import_is_copied_and_unlisting_keeps_the_copy() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("My wallpaper");
        let app = temp.path().join("data");
        fs::create_dir(&source)?;
        fs::write(source.join("index.html"), b"<!doctype html>")?;
        let db = Database::new(crate::core::db::open_in_memory()?);
        let quarantine = Quarantine::new(&app, Default::default());
        let config = import(&db, &quarantine, &app, &source)?;
        let pack = config.packages.last().expect("imported package");
        assert_eq!(pack.name, "My wallpaper");
        assert_eq!(pack.layout, Layout::PerMonitor);
        let copied_index = app.join("wallpapers").join(&pack.id).join("index.html");
        assert_eq!(fs::read(&copied_index)?, fs::read(source.join("index.html"))?);
        let config = unlist(&db, &pack.id)?;
        assert_eq!(config.packages.len(), 1);
        assert!(copied_index.is_file());
        assert!(source.join("index.html").is_file());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn protocol_rejects_symlinks_outside_the_package() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("package");
        let outside = dir.path().join("outside.html");
        fs::create_dir(&root)?;
        fs::write(&outside, b"private")?;
        if let Err(err) = std::os::windows::fs::symlink_file(outside, root.join("index.html")) {
            if err.raw_os_error() == Some(1314) {
                crate::core::test_support::privileged_operation_unavailable(
                    "protocol_rejects_symlinks_outside_the_package",
                    "creating symlinks requires Developer Mode or elevation",
                );
                return Ok(());
            }
            return Err(err);
        }
        assert!(resolve_asset(&root, "index.html").is_err());
        Ok(())
    }

    #[test]
    fn package_quota_bounds_file_size_total_size_and_file_count() -> io::Result<()> {
        let mut quota = PackageQuota::default();
        assert!(quota.file_budget(MAX_FILE_BYTES + 1).is_err());
        for _ in 0..MAX_PACKAGE_BYTES / MAX_FILE_BYTES {
            assert_eq!(quota.file_budget(MAX_FILE_BYTES)?, MAX_FILE_BYTES);
            quota.record(MAX_FILE_BYTES);
        }
        assert_eq!(quota.file_budget(0)?, 0);
        assert!(quota.file_budget(1).is_err());

        let mut quota = PackageQuota::default();
        for _ in 0..MAX_FILES {
            quota.file_budget(0)?;
            quota.record(0);
        }
        assert!(quota.file_budget(0).is_err());

        let mut output = Vec::new();
        assert!(copy_bounded(&b"abcd"[..], &mut output, 3).is_err());
        assert_eq!(output, b"abc");
        assert_eq!(copy_bounded(&b"abc"[..], io::sink(), 3)?, 3);
        Ok(())
    }

    #[test]
    fn only_single_link_live_files_are_allowed() {
        for (links, delete_pending, allowed) in [
            (0, false, false),
            (1, false, true),
            (2, false, false),
            (1, true, false),
        ] {
            assert_eq!(plain_file(pinned::StandardInfo { links, delete_pending }), allowed);
        }
    }

    #[test]
    fn failed_import_quarantines_the_staging_directory() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("source");
        let app = temp.path().join("data");
        fs::create_dir(&source)?;
        fs::write(source.join("index.html"), b"<!doctype html>")?;
        let outside = temp.path().join("outside.txt");
        fs::write(&outside, b"outside")?;
        fs::hard_link(&outside, source.join("linked.txt"))?;
        assert!(resolve_asset(&source, "linked.txt").is_err());

        let db = Database::new(crate::core::db::open_in_memory()?);
        let quarantine = Quarantine::new(&app, Default::default());
        assert!(import(&db, &quarantine, &app, &source).is_err());
        assert_eq!(load(&db)?.packages.len(), 1);
        assert!(fs::read_dir(app.join("wallpapers"))?.next().is_none());
        assert_eq!(db.with(|conn| quarantine.list_items(conn))?.len(), 1);
        assert_eq!(fs::read(outside)?, b"outside");
        Ok(())
    }

    #[test]
    fn protocol_rejects_unsafe_paths() {
        for path in [
            "/packs/pilot/../index.html",
            "/packs/pilot/%2e%2e/index.html",
            "/packs/pilot/..%5cindex.html",
            "/packs/pilot/%2findex.html",
            "/packs/pilot/%252e%252e/index.html",
            "/packs/pilot//index.html",
            "/packs/pilot/C:/index.html",
            "/packs/pilot/index.html:stream",
            "/packs/pilot/aux.txt",
        ] {
            assert!(asset_request(path).is_none(), "{path}");
        }
        assert_eq!(
            asset_request("/packs/pilot/media/some%20file.png"),
            Some(("pilot", "media/some file.png".to_owned()))
        );
    }
}
