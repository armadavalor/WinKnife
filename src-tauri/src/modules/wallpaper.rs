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
pub mod workshop;

const ID: &str = "wallpaper";
const PILOT: &str = "pilot";
const HOST: &str = "/host.html";
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_FILES: usize = 2_000;
const MAX_DIRECTORIES: usize = 2_000;
const MAX_THUMBNAIL_BYTES: u64 = 1024 * 1024;
/// Videos get their own budget: a 4K loop easily passes the 64 MiB file cap.
const MAX_VIDEO_BYTES: u64 = 1024 * 1024 * 1024;
/// Largest slice of a media file one protocol response carries.
const MAX_RANGE_BYTES: u64 = 4 * 1024 * 1024;
const VIDEO_EXTENSIONS: [&str; 3] = ["mp4", "webm", "mov"];
const THUMBNAILS: [&str; 5] =
    ["thumbnail.jpg", "preview.jpg", "preview.png", "preview.gif", "preview.webp"];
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
                layout: Layout::PerMonitor,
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

/// Import progress: bytes copied so far and, when known up front, the total.
pub type Progress<'a> = &'a mut dyn FnMut(u64, Option<u64>);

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
    progress: Progress<'_>,
) -> Result<Configuration> {
    let source = pin_directories(source, None)?;
    let (name, layout) = validate_pack(&source.path, &source.path)?;
    publish(db, quarantine, base, &source.path, name.clone(), layout, |stage| {
        copy_tree(&source.path, stage, &mut |copied| progress(copied, None))?;
        if validate_pack(stage, &source.path)? != (name, layout) {
            return Err(invalid("The wallpaper manifest changed during import."));
        }
        Ok(())
    })
}

/// Wrap one video file in the built-in player page and import it as a package.
pub fn import_video(
    db: &Database,
    quarantine: &Quarantine,
    base: &Path,
    source: &Path,
    progress: Progress<'_>,
) -> Result<Configuration> {
    import_video_with(db, quarantine, base, source, None, None, progress)
}

/// Shared by the plain video import and the Wallpaper Engine import, which
/// supplies the project title and its preview image.
fn import_video_with(
    db: &Database,
    quarantine: &Quarantine,
    base: &Path,
    source: &Path,
    title: Option<String>,
    preview: Option<&str>,
    progress: Progress<'_>,
) -> Result<Configuration> {
    let extension = video_extension(source)
        .ok_or_else(|| invalid("Choose an MP4, WebM or MOV video file."))?;
    let file_name = source.file_name().and_then(|name| name.to_str())
        .filter(|name| valid_component(name))
        .ok_or_else(|| invalid("Invalid video file name."))?;
    let parent = pin_directories(source.parent().ok_or_else(|| invalid("Missing video folder."))?, None)?;
    let source = parent.path.join(file_name);
    let name = title.filter(|title| !title.trim().is_empty()).unwrap_or_else(|| {
        Path::new(file_name).file_stem().and_then(|stem| stem.to_str()).unwrap_or(file_name).to_owned()
    });
    let video = format!("video.{extension}");
    let layout = Layout::PerMonitor;
    publish(db, quarantine, base, &source, name.clone(), layout, |stage| {
        let input = open_asset(&source, &parent)?;
        let size = input.metadata()?.len();
        if size > MAX_VIDEO_BYTES {
            return Err(quota_error());
        }
        copy_bounded(input, create_new(&stage.join(&video))?, MAX_VIDEO_BYTES, &mut |copied| {
            progress(copied, Some(size));
        })?;
        io::Write::write_all(&mut create_new(&stage.join("index.html"))?, video_page(&video).as_bytes())?;
        write_manifest(stage, &name, layout)?;
        if let Some(preview) = preview {
            copy_preview(&parent, preview, stage)?;
        }
        Ok(())
    })
}

/// Stage, check and register a new package; `outside` is the source the
/// library must not overlap.
fn publish(
    db: &Database,
    quarantine: &Quarantine,
    base: &Path,
    outside: &Path,
    name: String,
    layout: Layout,
    fill: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<Configuration> {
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
    let library = pin_directories(&base.join("wallpapers"), Some(outside))?;
    if library.path.starts_with(outside) || outside.starts_with(&library.path) {
        return Err(invalid("The package must be outside WinKnife's wallpaper library.").into());
    }

    let _busy = quarantine.begin(Operation::Clean)?;
    let staging = library.path.join(format!(".import-{id}"));
    let destination = library.path.join(&id);
    fs::create_dir(&staging)?;
    let mut cleanup = &staging;
    let result = (|| {
        let stage = pin_directories(&staging, None)?;
        fill(&stage.path)?;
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

fn video_extension(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    VIDEO_EXTENSIONS.into_iter().find(|known| *known == extension)
}

/// The built-in player: hardware-decoded `<video>`, no canvas copy, paused on
/// the engine's pause event and whenever the page is hidden.
fn video_page(file: &str) -> String {
    include_str!("../../wallpapers/video.html").replace("{{VIDEO}}", file)
}

fn create_new(path: &Path) -> io::Result<fs::File> {
    fs::OpenOptions::new().write(true).create_new(true).open(path)
}

fn write_manifest(stage: &Path, name: &str, layout: Layout) -> io::Result<()> {
    let manifest = serde_json::json!({ "name": name, "version": 1, "layout": layout });
    io::Write::write_all(&mut create_new(&stage.join("wallpaper.json"))?, manifest.to_string().as_bytes())
}

/// Copy an optional preview image beside the package files; a missing or
/// oversized preview only means no thumbnail.
fn copy_preview(parent: &PinnedDirectories, preview: &str, stage: &Path) -> io::Result<()> {
    let extension = Path::new(preview).extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase);
    let Some(extension) = extension.filter(|ext| matches!(ext.as_str(), "jpg" | "png" | "gif" | "webp")) else {
        return Ok(());
    };
    if !valid_component(preview) {
        return Ok(());
    }
    let input = match open_asset(&parent.path.join(preview), parent) {
        Ok(file) if file.metadata()?.len() <= MAX_THUMBNAIL_BYTES => file,
        Ok(_) => return Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    let output = create_new(&stage.join(format!("preview.{extension}")))?;
    copy_bounded(input, output, MAX_THUMBNAIL_BYTES, &mut |_| {})?;
    Ok(())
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

/// Video files draw on their own 1 GiB budget; everything else shares the
/// 256 MiB package budget at up to 64 MiB a file.
#[derive(Default)]
struct PackageQuota {
    files: usize,
    bytes: u64,
    video_bytes: u64,
}

impl PackageQuota {
    fn file_budget(&self, size: u64, video: bool) -> io::Result<u64> {
        let limit = if video {
            MAX_VIDEO_BYTES - self.video_bytes
        } else {
            MAX_FILE_BYTES.min(MAX_PACKAGE_BYTES - self.bytes)
        };
        if self.files >= MAX_FILES || size > limit {
            return Err(quota_error());
        }
        Ok(limit)
    }

    fn record(&mut self, bytes: u64, video: bool) {
        self.files += 1;
        if video {
            self.video_bytes += bytes;
        } else {
            self.bytes += bytes;
        }
    }
}

/// Copy at most `limit` bytes, reporting the running total after each chunk.
fn copy_bounded(
    mut input: impl Read,
    mut output: impl io::Write,
    limit: u64,
    progress: &mut dyn FnMut(u64),
) -> io::Result<u64> {
    let mut buffer = vec![0_u8; 1024 * 1024];
    let mut copied = 0_u64;
    let mut limited = input.by_ref().take(limit);
    loop {
        let read = match limited.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };
        output.write_all(&buffer[..read])?;
        copied += read as u64;
        progress(copied);
    }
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
    copy_bounded(file, &mut bytes, MAX_FILE_BYTES, &mut |_| {})?;
    Ok(bytes)
}

/// Requested byte span of a `Range: bytes=…` header, capped to one slice.
/// `None` asks for the start of the file; an unsatisfiable range is an error.
fn byte_range(header: Option<&str>, total: u64) -> Option<(u64, u64)> {
    let (start, end) = match header {
        None => (0, total.saturating_sub(1)),
        Some(header) => {
            let (first, last) = header.trim().strip_prefix("bytes=")?.split_once('-')?;
            if first.is_empty() {
                let suffix: u64 = last.parse().ok()?;
                (total.saturating_sub(suffix), total.saturating_sub(1))
            } else {
                let first: u64 = first.parse().ok()?;
                let last = if last.is_empty() { total.saturating_sub(1) } else { last.parse().ok()? };
                (first, last.min(total.saturating_sub(1)))
            }
        }
    };
    (start < total && start <= end).then(|| (start, end.min(start + MAX_RANGE_BYTES - 1)))
}

fn read_range(mut file: fs::File, start: u64, end: u64) -> io::Result<Vec<u8>> {
    io::Seek::seek(&mut file, io::SeekFrom::Start(start))?;
    let mut bytes = Vec::with_capacity(usize::try_from(end - start + 1).unwrap_or_default());
    file.take(end - start + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn copy_tree(source: &Path, destination: &Path, progress: &mut dyn FnMut(u64)) -> io::Result<()> {
    let mut pending = vec![(source.to_owned(), destination.to_owned())];
    let mut directories = 0;
    let mut quota = PackageQuota::default();
    let mut total = 0_u64;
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
                let video = video_extension(&target).is_some();
                let limit = quota.file_budget(input.metadata()?.len(), video)?;
                let copied = copy_bounded(input, create_new(&target)?, limit, &mut |copied| {
                    progress(total + copied);
                })?;
                total += copied;
                quota.record(copied, video);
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
        // QuickTime's container is close enough to MP4 that Chromium's MP4
        // demuxer plays the common H.264 .mov files.
        Some("mov") => "video/mp4",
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
    use tauri::http::{header, HeaderValue, StatusCode};
    let range = request.headers().get(header::RANGE).and_then(|value| value.to_str().ok());
    let result = (context.webview_label() == LABEL && request.method() == tauri::http::Method::GET)
        .then(|| asset_response(context.app_handle(), request.uri().path(), range))
        .flatten();
    let served = result.unwrap_or(Served {
        status: StatusCode::NOT_FOUND,
        mime: "text/plain",
        bytes: Vec::new(),
        content_range: None,
    });
    let mut response = Response::new(served.bytes);
    *response.status_mut() = served.status;
    let headers = response.headers_mut();
    headers.insert("content-type", HeaderValue::from_static(served.mime));
    if let Some(value) = served.content_range.and_then(|value| HeaderValue::from_str(&value).ok()) {
        headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        headers.insert(header::CONTENT_RANGE, value);
    }
    headers.insert("content-security-policy", tauri::http::HeaderValue::from_static(CSP));
    headers.insert("x-content-type-options", tauri::http::HeaderValue::from_static("nosniff"));
    headers.insert("x-dns-prefetch-control", tauri::http::HeaderValue::from_static("off"));
    headers.insert("cache-control", tauri::http::HeaderValue::from_static("no-store"));
    response
}

struct Served {
    status: tauri::http::StatusCode,
    mime: &'static str,
    bytes: Vec<u8>,
    content_range: Option<String>,
}

fn asset_response<R: Runtime>(
    app: &tauri::AppHandle<R>,
    path: &str,
    range: Option<&str>,
) -> Option<Served> {
    use tauri::http::StatusCode;
    if path == HOST {
        return Some(Served {
            status: StatusCode::OK,
            mime: "text/html; charset=utf-8",
            bytes: include_bytes!("../../wallpapers/host.html").to_vec(),
            content_range: None,
        });
    }
    let (id, relative) = asset_request(path)?;
    let db = crate::managed_database(app)?;
    let config = load(&db).ok()?;
    if config.selected()?.id != id || !config.preferences.enabled {
        return None;
    }
    let file = resolve_asset(&package_root(app, id)?, &relative).ok()?;
    let mime = mime(Path::new(&relative));
    if !(mime.starts_with("video/") || mime.starts_with("audio/")) {
        let bytes = read_asset(file).ok()?;
        return Some(Served { status: StatusCode::OK, mime, bytes, content_range: None });
    }
    // Media is streamed in slices so a 1 GiB video never sits in memory.
    let total = file.metadata().ok()?.len();
    let Some((start, end)) = byte_range(range, total) else {
        return Some(Served {
            status: StatusCode::RANGE_NOT_SATISFIABLE,
            mime,
            bytes: Vec::new(),
            content_range: Some(format!("bytes */{total}")),
        });
    };
    Some(Served {
        status: StatusCode::PARTIAL_CONTENT,
        mime,
        bytes: read_range(file, start, end).ok()?,
        content_range: Some(format!("bytes {start}-{end}/{total}")),
    })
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

/// A package's optional `thumbnail.jpg` (or the `preview.*` a Wallpaper
/// Engine project brings), read with the same link and path checks as the
/// asset protocol; missing or over 1 MiB means none.
fn read_thumbnail(root: &Path) -> Option<Vec<u8>> {
    THUMBNAILS.into_iter().find_map(|name| {
        let file = resolve_asset(root, name).ok()?;
        if file.metadata().ok()?.len() > MAX_THUMBNAIL_BYTES {
            return None;
        }
        read_asset(file).ok()
    })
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
        let config = set_layout(&db, PILOT, Layout::VirtualDesktop).unwrap();
        assert_eq!(config.selected().map(|pack| pack.layout), Some(Layout::VirtualDesktop));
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
        assert_eq!(config.selected().map(|pack| pack.layout), Some(Layout::PerMonitor));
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
        let config = import(&db, &quarantine, &app, &source, &mut |_, _| {})?;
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
        assert!(quota.file_budget(MAX_FILE_BYTES + 1, false).is_err());
        for _ in 0..MAX_PACKAGE_BYTES / MAX_FILE_BYTES {
            assert_eq!(quota.file_budget(MAX_FILE_BYTES, false)?, MAX_FILE_BYTES);
            quota.record(MAX_FILE_BYTES, false);
        }
        assert_eq!(quota.file_budget(0, false)?, 0);
        assert!(quota.file_budget(1, false).is_err());
        // A full package budget leaves the separate video budget untouched.
        assert_eq!(quota.file_budget(MAX_FILE_BYTES + 1, true)?, MAX_VIDEO_BYTES);
        quota.record(MAX_VIDEO_BYTES - 1, true);
        assert_eq!(quota.file_budget(1, true)?, 1);
        assert!(quota.file_budget(2, true).is_err());

        let mut quota = PackageQuota::default();
        for _ in 0..MAX_FILES {
            quota.file_budget(0, true)?;
            quota.record(0, true);
        }
        assert!(quota.file_budget(0, false).is_err());

        let mut output = Vec::new();
        assert!(copy_bounded(&b"abcd"[..], &mut output, 3, &mut |_| {}).is_err());
        assert_eq!(output, b"abc");
        let mut reported = Vec::new();
        assert_eq!(copy_bounded(&b"abc"[..], io::sink(), 3, &mut |copied| reported.push(copied))?, 3);
        assert_eq!(reported, [3]);
        Ok(())
    }

    #[test]
    fn video_import_wraps_the_file_in_the_player_page() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let app = temp.path().join("data");
        let source = temp.path().join("Ocean Loop.MP4");
        fs::write(&source, b"mp4 bytes")?;
        let db = Database::new(crate::core::db::open_in_memory()?);
        let quarantine = Quarantine::new(&app, Default::default());
        let mut reports = Vec::new();
        let config = import_video(&db, &quarantine, &app, &source, &mut |copied, total| {
            reports.push((copied, total));
        })?;
        assert_eq!(reports, [(9, Some(9))]);
        let pack = config.packages.last().expect("video package");
        assert_eq!((pack.name.as_str(), pack.layout), ("Ocean Loop", Layout::PerMonitor));
        let root = app.join("wallpapers").join(&pack.id);
        assert_eq!(fs::read(root.join("video.mp4"))?, b"mp4 bytes");
        assert_eq!(validate_pack(&root, &root)?, ("Ocean Loop".to_owned(), Layout::PerMonitor));

        let text = temp.path().join("notes.txt");
        fs::write(&text, b"text")?;
        assert!(import_video(&db, &quarantine, &app, &text, &mut |_, _| {}).is_err());
        Ok(())
    }

    #[test]
    fn video_page_plays_muted_hardware_video_and_honours_pause() {
        let page = video_page("video.webm");
        assert!(page.contains(r#"<video src="video.webm" autoplay muted loop playsinline"#));
        assert!(page.contains("object-fit: cover"));
        assert!(page.contains("winknife:pause") && page.contains("visibilitychange"));
        assert!(!page.contains("{{VIDEO}}") && !page.contains("canvas>"));
        assert_eq!(video_extension(Path::new("a.MOV")), Some("mov"));
        assert_eq!(video_extension(Path::new("a.mkv")), None);
    }

    #[test]
    fn media_ranges_are_parsed_and_capped() {
        let big = 10 * MAX_RANGE_BYTES;
        assert_eq!(byte_range(None, 100), Some((0, 99)));
        assert_eq!(byte_range(Some("bytes=0-"), big), Some((0, MAX_RANGE_BYTES - 1)));
        assert_eq!(byte_range(Some("bytes=10-19"), 100), Some((10, 19)));
        assert_eq!(byte_range(Some("bytes=90-500"), 100), Some((90, 99)));
        assert_eq!(byte_range(Some("bytes=-10"), 100), Some((90, 99)));
        for bad in ["bytes=100-", "bytes=5-2", "items=0-1", "bytes=a-b", "bytes=0-1,4-5"] {
            assert_eq!(byte_range(Some(bad), 100), None, "{bad}");
        }
        assert_eq!(byte_range(None, 0), None);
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
        assert!(import(&db, &quarantine, &app, &source, &mut |_, _| {}).is_err());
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
