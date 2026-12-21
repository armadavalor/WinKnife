//! Wallpaper Engine projects: read `project.json`, import the video and web
//! types, and refuse the scene and application types plainly. Nothing in a
//! project is ever executed.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{
    import_video_with, invalid, pin_directories, publish, read_asset, resolve_asset,
    valid_component, video_extension, write_manifest, Configuration, Layout, Progress,
};
use crate::core::db::Database;
use crate::core::error::Result;
use crate::core::quarantine::Quarantine;

const MAX_PREVIEW_BYTES: u64 = 4 * 1024 * 1024;
/// Folders under a Steam library that hold Wallpaper Engine projects
/// (431960 is its Steam app id).
const PROJECT_DIRS: [&str; 2] = [
    "steamapps/workshop/content/431960",
    "steamapps/common/wallpaper_engine/projects/myprojects",
];

/// What a project contains, as far as WinKnife is concerned.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Video,
    Web,
    /// Wallpaper Engine's own scene format, not readable outside it.
    Scene,
    /// An executable; WinKnife never runs one.
    Application,
    Unknown,
}

/// One project found in a Steam library, for the import list.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub path: PathBuf,
    pub title: String,
    pub kind: Kind,
    pub has_preview: bool,
    /// The project declares settings that Wallpaper Engine would pass in
    /// through its property API; WinKnife shows the defaults.
    pub uses_properties: bool,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    file: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    preview: String,
    #[serde(default)]
    general: Option<General>,
}

#[derive(Deserialize)]
struct General {
    #[serde(default)]
    properties: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Eq, PartialEq)]
struct Parsed {
    kind: Kind,
    title: String,
    file: String,
    preview: String,
    uses_properties: bool,
}

fn parse(bytes: &[u8]) -> io::Result<Parsed> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let raw: Raw = serde_json::from_slice(bytes)?;
    let kind = match raw.kind.to_ascii_lowercase().as_str() {
        "video" => Kind::Video,
        "web" => Kind::Web,
        "scene" => Kind::Scene,
        "application" => Kind::Application,
        _ => Kind::Unknown,
    };
    // Every web project gets a scheme colour by default; anything more is a
    // setting the page expects Wallpaper Engine to deliver.
    let uses_properties = raw
        .general
        .is_some_and(|general| general.properties.keys().any(|key| key != "schemecolor"));
    Ok(Parsed { kind, title: raw.title.trim().to_owned(), file: raw.file, preview: raw.preview, uses_properties })
}

fn read_project(folder: &Path) -> io::Result<Parsed> {
    parse(&read_asset(resolve_asset(folder, "project.json")?)?)
}

/// Import a Wallpaper Engine project folder: a video becomes a video package,
/// a web project is copied as an offline HTML package.
pub fn import(
    db: &Database,
    quarantine: &Quarantine,
    base: &Path,
    folder: &Path,
    progress: Progress<'_>,
) -> Result<Configuration> {
    let source = pin_directories(folder, None)?;
    let project = read_project(&source.path)?;
    let title = Some(project.title.clone()).filter(|title| !title.is_empty());
    match project.kind {
        Kind::Video => {
            if !valid_component(&project.file) || video_extension(Path::new(&project.file)).is_none() {
                return Err(invalid("This Wallpaper Engine video is not an MP4, WebM or MOV file.").into());
            }
            let preview = Some(project.preview.as_str()).filter(|name| !name.is_empty());
            import_video_with(db, quarantine, base, &source.path.join(&project.file), title, preview, progress)
        }
        Kind::Web => {
            let entry = if project.file.is_empty() { "index.html" } else { project.file.as_str() };
            resolve_asset(&source.path, entry)?;
            let name = title.unwrap_or_else(|| folder_name(&source.path));
            let layout = Layout::PerMonitor;
            publish(db, quarantine, base, &source.path, name.clone(), layout, |stage| {
                super::copy_tree(&source.path, stage, &mut |copied| progress(copied, None))?;
                if entry != "index.html" {
                    let page = redirect_page(entry);
                    io::Write::write_all(&mut super::create_new(&stage.join("index.html"))?, page.as_bytes())?;
                }
                write_manifest(stage, &name, layout)
            })
        }
        Kind::Scene => Err(invalid(
            "Wallpaper Engine scene wallpapers use its own closed format and cannot be imported.",
        )
        .into()),
        Kind::Application => Err(invalid(
            "Wallpaper Engine application wallpapers are programs; WinKnife does not run them.",
        )
        .into()),
        Kind::Unknown => Err(invalid("This folder is not a Wallpaper Engine video or web project.").into()),
    }
}

fn folder_name(path: &Path) -> String {
    path.file_name().and_then(|name| name.to_str()).unwrap_or("Wallpaper Engine").to_owned()
}

/// Entry page for a web project whose start file is not `index.html`.
fn redirect_page(entry: &str) -> String {
    let target: String = entry
        .split('/')
        .map(|part| {
            part.bytes()
                .map(|byte| match byte {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        (byte as char).to_string()
                    }
                    _ => format!("%{byte:02X}"),
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("/");
    format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Wallpaper</title>\
         <script>location.replace(\"{target}\" + location.search)</script>"
    )
}

/// Projects in every Steam library on this machine, sorted by title.
pub fn list() -> Vec<Project> {
    let mut projects: Vec<Project> = steam_libraries()
        .iter()
        .flat_map(|library| PROJECT_DIRS.iter().map(move |dir| library.join(dir)))
        .filter_map(|dir| fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let project = read_project(&path).ok()?;
            let has_preview = !project.preview.is_empty() && preview_file(&path).is_ok();
            Some(Project {
                title: if project.title.is_empty() { folder_name(&path) } else { project.title },
                path,
                kind: project.kind,
                has_preview,
                uses_properties: project.uses_properties,
            })
        })
        .collect();
    projects.sort_by_key(|project| project.title.to_lowercase());
    projects
}

fn preview_file(folder: &Path) -> io::Result<fs::File> {
    let preview = read_project(folder)?.preview;
    let extension = Path::new(&preview).extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase);
    if !valid_component(&preview)
        || !extension.is_some_and(|ext| matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "gif" | "webp"))
    {
        return Err(invalid("The project has no preview image."));
    }
    resolve_asset(folder, &preview)
}

/// A project's preview image, or `None` when it has none or it is too large.
///
/// # Errors
/// Returns an error when the folder is not a readable project.
pub fn preview(folder: &Path) -> Result<Option<Vec<u8>>> {
    let source = pin_directories(folder, None)?;
    let file = match preview_file(&source.path) {
        Ok(file) => file,
        Err(err) if matches!(err.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidInput) => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    if file.metadata()?.len() > MAX_PREVIEW_BYTES {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    io::Read::read_to_end(&mut io::Read::take(file, MAX_PREVIEW_BYTES), &mut bytes)?;
    Ok(Some(bytes))
}

#[cfg(windows)]
fn steam_libraries() -> Vec<PathBuf> {
    use crate::core::platform::registry::{Hive, Registry, SystemRegistry};

    let steam = SystemRegistry
        .value(Hive::CurrentUser, "Software\\Valve\\Steam", "SteamPath")
        .ok()
        .flatten()
        .and_then(|value| value.as_string())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Program Files (x86)\\Steam"));
    let folders = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    let mut libraries = vec![steam];
    for path in library_paths(&folders) {
        if !libraries.contains(&path) {
            libraries.push(path);
        }
    }
    libraries
}

#[cfg(not(windows))]
fn steam_libraries() -> Vec<PathBuf> {
    Vec::new()
}

/// The `"path"` entries of Steam's `libraryfolders.vdf`.
fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("\"path\"")?.trim();
            let value = rest.strip_prefix('"')?.strip_suffix('"')?;
            Some(PathBuf::from(value.replace("\\\\", "\\")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_types_are_classified() -> io::Result<()> {
        let video = parse(br#"{"type":"video","file":"loop.mp4","title":" Rain ","preview":"preview.jpg"}"#)?;
        assert_eq!(
            video,
            Parsed {
                kind: Kind::Video,
                title: "Rain".to_owned(),
                file: "loop.mp4".to_owned(),
                preview: "preview.jpg".to_owned(),
                uses_properties: false,
            }
        );
        let web = parse(
            b"\xEF\xBB\xBF{\"type\":\"Web\",\"file\":\"index.html\",\"general\":{\"properties\":\
              {\"schemecolor\":{},\"speed\":{\"value\":3}}}}",
        )?;
        assert_eq!((web.kind, web.uses_properties), (Kind::Web, true));
        let plain = parse(br#"{"type":"web","general":{"properties":{"schemecolor":{}}}}"#)?;
        assert!(!plain.uses_properties);
        assert_eq!(parse(br#"{"type":"scene","file":"scene.json"}"#)?.kind, Kind::Scene);
        assert_eq!(parse(br#"{"type":"application","file":"a.exe"}"#)?.kind, Kind::Application);
        assert_eq!(parse(br"{}")?.kind, Kind::Unknown);
        assert!(parse(b"{").is_err());
        Ok(())
    }

    #[test]
    fn library_folders_are_read_from_vdf() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\
                   \t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}";
        assert_eq!(
            library_paths(vdf),
            vec![PathBuf::from("C:\\Program Files (x86)\\Steam"), PathBuf::from("D:\\SteamLibrary")]
        );
    }

    #[test]
    fn redirect_page_escapes_the_entry() {
        let page = redirect_page("site/main page\".html");
        assert!(page.contains("\"site/main%20page%22.html\""));
    }

    fn setup() -> io::Result<(tempfile::TempDir, Database, Quarantine, PathBuf)> {
        let temp = tempfile::tempdir()?;
        let app = temp.path().join("data");
        let db = Database::new(crate::core::db::open_in_memory().map_err(io::Error::other)?);
        let quarantine = Quarantine::new(&app, Default::default());
        Ok((temp, db, quarantine, app))
    }

    #[test]
    fn video_and_web_projects_import_and_others_are_refused() -> Result<()> {
        let (temp, db, quarantine, app) = setup()?;
        let video = temp.path().join("1001");
        fs::create_dir(&video)?;
        fs::write(video.join("project.json"), br#"{"type":"video","file":"clip.webm","title":"Rain","preview":"preview.jpg"}"#)?;
        fs::write(video.join("clip.webm"), b"webm")?;
        fs::write(video.join("preview.jpg"), b"jpeg")?;
        let config = import(&db, &quarantine, &app, &video, &mut |_, _| {})?;
        let pack = config.packages.last().expect("video package");
        assert_eq!((pack.name.as_str(), pack.layout), ("Rain", Layout::PerMonitor));
        let root = app.join("wallpapers").join(&pack.id);
        assert_eq!(fs::read(root.join("video.webm"))?, b"webm");
        assert!(fs::read_to_string(root.join("index.html"))?.contains("src=\"video.webm\""));
        assert_eq!(super::super::read_thumbnail(&root), Some(b"jpeg".to_vec()));

        let web = temp.path().join("1002");
        fs::create_dir(&web)?;
        fs::write(web.join("project.json"), br#"{"type":"web","file":"main.html","title":"Clock"}"#)?;
        fs::write(web.join("main.html"), b"<!doctype html>")?;
        let config = import(&db, &quarantine, &app, &web, &mut |_, _| {})?;
        let pack = config.packages.last().expect("web package");
        let root = app.join("wallpapers").join(&pack.id);
        assert_eq!(pack.name, "Clock");
        assert!(fs::read_to_string(root.join("index.html"))?.contains("\"main.html\""));
        assert!(fs::read_to_string(root.join("wallpaper.json"))?.contains("\"per-monitor\""));

        for kind in ["scene", "application", "preset"] {
            let folder = temp.path().join(kind);
            fs::create_dir(&folder)?;
            fs::write(folder.join("project.json"), format!(r#"{{"type":"{kind}","file":"x"}}"#))?;
            assert!(import(&db, &quarantine, &app, &folder, &mut |_, _| {}).is_err(), "{kind}");
        }
        assert_eq!(load_count(&db)?, 3);
        Ok(())
    }

    fn load_count(db: &Database) -> Result<usize> {
        Ok(super::super::load(db)?.packages.len())
    }

    #[test]
    fn previews_must_be_named_images() -> Result<()> {
        let temp = tempfile::tempdir()?;
        fs::write(temp.path().join("project.json"), br#"{"type":"video","preview":"../secret.jpg"}"#)?;
        assert_eq!(preview(temp.path())?, None);
        fs::write(temp.path().join("project.json"), br#"{"type":"video","preview":"preview.gif"}"#)?;
        assert_eq!(preview(temp.path())?, None);
        fs::write(temp.path().join("preview.gif"), b"gif")?;
        assert_eq!(preview(temp.path())?, Some(b"gif".to_vec()));
        Ok(())
    }
}
