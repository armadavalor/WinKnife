//! Screens on, off, mirrored or extended, saved layouts, and one-step undo.
//!
//! The same choices as Windows + P plus what it lacks: turning off one screen
//! and named layouts. A change the user may not be able to see (a layout this
//! PC has not shown before, or one that keeps no screen that is on now) must be
//! confirmed within a few seconds or the previous one returns, so a dark screen
//! never needs a restart to fix. Windows remembers a layout only once it stays.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::core::db::Database;
use crate::core::module::{ModuleCapabilities, ModuleCategory, ModuleManifest, ToolModule};
use crate::core::platform::displays::{DisplayControl, Layout, Output, Placement, Topology};
use crate::core::settings;

const ID: &str = "displays";
const MAX_PRESETS: usize = 20;
/// Remembered layouts; old ones only cost one more confirmation.
const MAX_SEEN: usize = 50;

/// Sidebar entry for the display switcher.
#[derive(Default)]
pub struct DisplaysModule;

impl ToolModule for DisplaysModule {
    fn id(&self) -> &'static str {
        ID
    }

    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: ID.into(),
            name: "Displays".into(),
            description: "Extend, mirror or turn off screens, and save layouts as presets.".into(),
            icon: "monitor".into(),
            category: ModuleCategory::System,
            capabilities: ModuleCapabilities::NONE,
        }
    }
}

/// One connected screen as the page and the tray show it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayRow {
    pub(crate) id: String,
    /// The maker's name, numbered when two are alike; most built-in panels have none.
    pub(crate) name: Option<String>,
    pub(crate) internal: bool,
    /// Position and mode; `null` while the screen is off.
    pub(crate) placement: Option<Placement>,
}

/// A saved layout, without the screens' details.
#[derive(Clone, Debug, Serialize)]
pub struct PresetRow {
    pub(crate) id: String,
    pub(crate) name: String,
    /// Whether every screen it needs is connected.
    pub(crate) available: bool,
    /// Whether it is the layout in use.
    pub(crate) current: bool,
}

/// Everything the page and the tray menu show.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplaysView {
    pub(crate) displays: Vec<DisplayRow>,
    pub(crate) topology: Option<Topology>,
    pub(crate) presets: Vec<PresetRow>,
    pub(crate) can_undo: bool,
}

/// A change the user asked for.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    Topology { topology: Topology },
    Display { id: String, on: bool },
    Preset { id: String },
    Undo,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Preset {
    id: String,
    name: String,
    layout: Vec<(String, Placement)>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Saved {
    presets: Vec<Preset>,
    /// Layouts that were on screen and usable (see [`signature`]).
    seen: Vec<String>,
    /// The layout before the last change.
    undo: Vec<(String, Placement)>,
}

/// Why a request was refused, as a stable code for the interface.
#[derive(Debug, PartialEq)]
pub(crate) enum Refusal {
    LastDisplay,
    NotConnected,
    NameInvalid,
    TooMany,
    Busy,
    Failed(String),
}

impl Refusal {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::LastDisplay => "displays_last",
            Self::NotConnected => "displays_not_connected",
            Self::NameInvalid => "displays_name",
            Self::TooMany => "displays_too_many",
            Self::Busy => "displays_busy",
            Self::Failed(_) => "displays_failed",
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LastDisplay => f.write_str("At least one screen has to stay on."),
            Self::NotConnected => f.write_str("A screen in this layout is not connected."),
            Self::NameInvalid => f.write_str("Give the preset a name of up to 60 characters."),
            Self::TooMany => write!(f, "Up to {MAX_PRESETS} presets can be saved."),
            Self::Busy => f.write_str("The last display change is still waiting for an answer."),
            Self::Failed(detail) => write!(f, "Windows did not accept the change: {detail}"),
        }
    }
}

impl From<String> for Refusal {
    fn from(detail: String) -> Self {
        Self::Failed(detail)
    }
}

/// Applies changes one at a time.
pub struct DisplaysService {
    platform: Arc<dyn DisplayControl>,
    read_only: bool,
    /// Held for a whole change, its question included: a second one must not
    /// start from a layout that may still be taken back.
    busy: Mutex<()>,
}

fn placed(outputs: &[Output]) -> Vec<(String, Placement)> {
    outputs
        .iter()
        .filter_map(|output| Some((output.id.clone(), output.placement.clone()?)))
        .collect()
}

fn is_connected(outputs: &[Output], layout: &[(String, Placement)]) -> bool {
    layout.iter().all(|(id, _)| outputs.iter().any(|output| output.id == *id))
}

/// Windows needs one screen at 0,0: that is the main one.
fn anchored(mut layout: Vec<(String, Placement)>) -> Vec<(String, Placement)> {
    if !layout.iter().any(|(_, place)| (place.x, place.y) == (0, 0)) {
        if let Some((x, y)) = layout.first().map(|(_, place)| (place.x, place.y)) {
            for (_, place) in &mut layout {
                place.x -= x;
                place.y -= y;
            }
        }
    }
    layout
}

/// What makes a layout "the same" for trust and for marking a preset as
/// current: which screens show what, where. Source numbers and refresh rates
/// are left out, because Windows is free to hand out others.
fn signature(layout: &[(String, Placement)]) -> String {
    let mut parts: Vec<String> = layout
        .iter()
        .map(|(id, p)| format!("{id}@{},{} {}x{} r{}", p.x, p.y, p.width, p.height, p.rotation))
        .collect();
    parts.sort();
    parts.join("|")
}

fn wanted(layout: Vec<(String, Placement)>) -> Layout {
    layout.into_iter().map(|(id, place)| (id, Some(place))).collect()
}

impl DisplaysService {
    pub(crate) fn new(platform: Arc<dyn DisplayControl>, read_only: bool) -> Self {
        Self { platform, read_only, busy: Mutex::new(()) }
    }

    pub(crate) fn view(&self, db: &Database) -> Result<DisplaysView, Refusal> {
        let outputs = self.platform.outputs()?;
        let current = signature(&placed(&outputs));
        let connected = |layout: &[(String, Placement)]| is_connected(&outputs, layout);
        let saved = load(db)?;
        let mut names: Vec<&str> = Vec::new();
        let displays = outputs.iter().map(|output| {
            let name = output.name.as_deref().map(|name| {
                names.push(name);
                match names.iter().filter(|other| **other == name).count() {
                    1 => name.to_owned(),
                    count => format!("{name} ({count})"),
                }
            });
            DisplayRow {
                id: output.id.clone(),
                name,
                internal: output.internal,
                placement: output.placement.clone(),
            }
        }).collect();
        Ok(DisplaysView {
            displays,
            topology: self.platform.topology(),
            can_undo: !saved.undo.is_empty() && connected(&saved.undo) && signature(&saved.undo) != current,
            presets: saved.presets.into_iter().map(|preset| PresetRow {
                available: connected(&preset.layout),
                current: signature(&preset.layout) == current,
                id: preset.id,
                name: preset.name,
            }).collect(),
        })
    }

    /// Make a change. `keep` is asked once the new layout is on screen, unless
    /// this PC has shown it before and a screen that was on stays on; answering
    /// no puts the old one back.
    /// Returns whether the change stayed.
    pub(crate) fn change(
        &self,
        db: &Database,
        change: &Change,
        keep: impl FnOnce() -> bool,
    ) -> Result<bool, Refusal> {
        if self.read_only {
            return Err(Refusal::Failed("display changes are disabled in a dry run".into()));
        }
        let _busy = self.busy.try_lock().map_err(|_| Refusal::Busy)?;
        let outputs = self.platform.outputs()?;
        let before = placed(&outputs);
        let mut saved = load(db)?;
        match change {
            Change::Topology { topology } => self.platform.set_topology(*topology)?,
            Change::Display { id, on } => {
                let output = outputs.iter().find(|output| output.id == *id).ok_or(Refusal::NotConnected)?;
                if output.placement.is_some() == *on {
                    return Ok(true);
                }
                let mut layout = before.clone();
                layout.retain(|(other, _)| other != id);
                if layout.is_empty() && !on {
                    return Err(Refusal::LastDisplay);
                }
                let mut layout = wanted(anchored(layout));
                if *on {
                    layout.push((id.clone(), None));
                    // Back to where it was when this only takes back the last change.
                    let same_screens = |(id, _): &(String, Placement)| layout.iter().any(|(other, _)| other == id);
                    if saved.undo.len() == layout.len() && saved.undo.iter().all(same_screens) {
                        layout = wanted(saved.undo.clone());
                    }
                }
                self.platform.apply(&layout)?;
            }
            Change::Preset { id } => {
                let preset = saved.presets.iter().find(|preset| preset.id == *id)
                    .ok_or_else(|| Refusal::Failed("unknown preset".into()))?;
                self.apply_connected(&outputs, preset.layout.clone())?;
            }
            Change::Undo => {
                if saved.undo.is_empty() {
                    return Ok(true);
                }
                self.apply_connected(&outputs, saved.undo.clone())?;
            }
        }
        // An unreadable result counts as a new layout, so it gets the question.
        let shown = self.platform.outputs().map(|outputs| placed(&outputs)).unwrap_or_default();
        let after = signature(&shown);
        let old = signature(&before);
        if after == old {
            return Ok(true);
        }
        let stays_on = shown.iter().any(|(id, _)| before.iter().any(|(other, _)| other == id));
        if !(stays_on && saved.seen.contains(&after)) && !keep() {
            self.platform.apply(&wanted(before))
                .or_else(|_| self.platform.set_topology(Topology::Extend))?;
            self.save_layout();
            return Ok(false);
        }
        self.save_layout();
        for signature in [old, after] {
            if !signature.is_empty() && !saved.seen.contains(&signature) {
                saved.seen.push(signature);
            }
        }
        let excess = saved.seen.len().saturating_sub(MAX_SEEN);
        saved.seen.drain(..excess);
        update(db, |stored| {
            stored.seen = saved.seen;
            stored.undo = before;
            Ok(())
        })?;
        Ok(true)
    }

    /// The change itself worked, so a refusal here only costs a restart its layout.
    fn save_layout(&self) {
        if let Err(error) = self.platform.save() {
            tracing::warn!(%error, "Windows did not store the display layout");
        }
    }

    fn apply_connected(&self, outputs: &[Output], layout: Vec<(String, Placement)>) -> Result<(), Refusal> {
        if !is_connected(outputs, &layout) {
            return Err(Refusal::NotConnected);
        }
        Ok(self.platform.apply(&wanted(layout))?)
    }

    /// Save the layout in use under a name; the same name is replaced.
    pub(crate) fn save_preset(&self, db: &Database, name: &str) -> Result<(), Refusal> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
            return Err(Refusal::NameInvalid);
        }
        let layout = placed(&self.platform.outputs()?);
        if layout.is_empty() {
            return Err(Refusal::Failed("no active display to save".into()));
        }
        update(db, |saved| {
            // It is on screen right now, so applying it later needs no question.
            let seen = signature(&layout);
            if !saved.seen.contains(&seen) {
                saved.seen.push(seen);
            }
            if let Some(preset) = saved.presets.iter_mut().find(|preset| preset.name == name) {
                preset.layout = layout;
            } else if saved.presets.len() >= MAX_PRESETS {
                return Err(Refusal::TooMany);
            } else {
                let id = uuid::Uuid::new_v4().to_string();
                saved.presets.push(Preset { id, name: name.to_owned(), layout });
            }
            Ok(())
        })
    }

    pub(crate) fn delete_preset(&self, db: &Database, id: &str) -> Result<(), Refusal> {
        update(db, |saved| {
            saved.presets.retain(|preset| preset.id != id);
            Ok(())
        })
    }
}

fn load(db: &Database) -> Result<Saved, Refusal> {
    db.with(|conn| Ok(settings::get_module(conn, ID)?.unwrap_or_default()))
        .map_err(|error| Refusal::Failed(error.to_string()))
}

fn update(db: &Database, change: impl FnOnce(&mut Saved) -> Result<(), Refusal>) -> Result<(), Refusal> {
    let mut outcome = Ok(());
    db.with(|conn| {
        let mut saved: Saved = settings::get_module(conn, ID)?.unwrap_or_default();
        outcome = change(&mut saved);
        if outcome.is_ok() {
            settings::set_module(conn, ID, &saved)?;
        }
        Ok(())
    }).map_err(|error| Refusal::Failed(error.to_string()))?;
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::db;

    /// Two side-by-side screens; "a" is the main one. The second list is what
    /// Windows would return to after a restart.
    struct Fake(Mutex<Vec<Output>>, Mutex<Vec<(String, Placement)>>);

    fn place(x: i32, group: u32) -> Placement {
        Placement { x, y: 0, width: 1920, height: 1080, refresh: (60, 1), rotation: 1, scaling: 1, group }
    }

    impl DisplayControl for Fake {
        fn outputs(&self) -> Result<Vec<Output>, String> {
            Ok(self.0.lock().unwrap().clone())
        }

        fn topology(&self) -> Option<Topology> {
            None
        }

        fn set_topology(&self, topology: Topology) -> Result<(), String> {
            let on = |id: &str, place| (id.to_owned(), Some(place));
            self.apply(&match topology {
                Topology::Internal => vec![on("a", place(0, 0))],
                Topology::Clone => vec![on("a", place(0, 0)), on("b", place(0, 0))],
                Topology::Extend => vec![on("a", place(0, 0)), on("b", place(1920, 1))],
                Topology::External => vec![on("b", place(0, 0))],
            })
        }

        fn apply(&self, layout: &Layout) -> Result<(), String> {
            assert!(layout.iter().any(|(_, p)| p.as_ref().is_some_and(|p| (p.x, p.y) == (0, 0))));
            for output in self.0.lock().unwrap().iter_mut() {
                output.placement = layout.iter().find(|(id, _)| *id == output.id)
                    .map(|(_, p)| p.clone().unwrap_or_else(|| place(1920, 1)));
            }
            Ok(())
        }

        fn save(&self) -> Result<(), String> {
            *self.1.lock().unwrap() = placed(&self.outputs()?);
            Ok(())
        }
    }

    fn fixture(read_only: bool) -> (DisplaysService, Arc<Fake>, Database) {
        let output = |id: &str, x, group| Output {
            id: id.into(), name: Some("LG".into()), internal: false, placement: Some(place(x, group)),
        };
        let fake = Arc::new(Fake(
            Mutex::new(vec![output("a", 0, 0), output("b", 1920, 1)]),
            Mutex::default(),
        ));
        (DisplaysService::new(fake.clone(), read_only), fake, Database::new(db::open_in_memory().unwrap()))
    }

    fn on(fake: &Fake) -> Vec<(String, i32)> {
        placed(&fake.outputs().unwrap()).into_iter().map(|(id, place)| (id, place.x)).collect()
    }

    fn toggle(id: &str, on: bool) -> Change {
        Change::Display { id: id.into(), on }
    }

    #[test]
    fn turning_off_the_main_screen_makes_the_other_one_main() {
        let (service, fake, db) = fixture(false);
        assert_eq!(service.change(&db, &toggle("a", false), || true), Ok(true));
        assert_eq!(on(&fake), [("b".to_owned(), 0)]);
        assert_eq!(service.change(&db, &toggle("b", false), || true), Err(Refusal::LastDisplay));
        assert_eq!(service.change(&db, &toggle("gone", true), || true), Err(Refusal::NotConnected));
        // Turning it back on, like undo, restores the exact old arrangement.
        for change in [toggle("a", true), toggle("a", false), Change::Undo] {
            assert_eq!(service.change(&db, &change, || panic!("seen before")), Ok(true));
        }
        assert_eq!(on(&fake), [("a".to_owned(), 0), ("b".to_owned(), 1920)]);
    }

    #[test]
    fn an_unconfirmed_new_layout_goes_back_and_a_confirmed_one_is_not_asked_again() {
        let (service, fake, db) = fixture(false);
        let second = Change::Topology { topology: Topology::External };
        let extend = Change::Topology { topology: Topology::Extend };
        let answer = || {
            // The page and the tray stay readable while the question is open.
            assert_eq!(service.view(&db).unwrap().displays.len(), 2);
            assert_eq!(service.change(&db, &extend, || true), Err(Refusal::Busy));
            assert!(fake.1.lock().unwrap().is_empty(), "a restart now brings the old layout back");
            false
        };
        assert_eq!(service.change(&db, &second, answer), Ok(false));
        assert_eq!(on(&fake).len(), 2);
        assert_eq!(fake.1.lock().unwrap().len(), 2);
        assert!(!service.view(&db).unwrap().can_undo);

        assert_eq!(service.change(&db, &second, || true), Ok(true));
        assert_eq!(service.change(&db, &extend, || panic!("seen before")), Ok(true));
        assert_eq!(service.change(&db, &second, || panic!("confirmed before")), Ok(true));
    }

    #[test]
    fn a_known_layout_is_asked_again_when_every_lit_screen_goes_dark() {
        let (service, fake, db) = fixture(false);
        for topology in [Topology::Internal, Topology::External] {
            service.change(&db, &Change::Topology { topology }, || true).unwrap();
        }
        let first = Change::Topology { topology: Topology::Internal };
        assert_eq!(service.change(&db, &first, || false), Ok(false), "it may be switched off");
        assert_eq!(on(&fake), [("b".to_owned(), 0)]);
    }

    #[test]
    fn presets_restore_the_saved_layout_and_need_their_screens() {
        let (service, fake, db) = fixture(false);
        service.save_preset(&db, " Desk ").unwrap();
        assert_eq!(service.save_preset(&db, "  "), Err(Refusal::NameInvalid));
        service.change(&db, &toggle("b", false), || true).unwrap();
        service.save_preset(&db, "Focus").unwrap();
        let view = service.view(&db).unwrap();
        assert_eq!(view.displays[1].name.as_deref(), Some("LG (2)"));
        let rows: Vec<_> = view.presets.iter().map(|p| (p.name.as_str(), p.available, p.current)).collect();
        assert_eq!(rows, [("Desk", true, false), ("Focus", true, true)]);

        let desk = Change::Preset { id: view.presets[0].id.clone() };
        assert_eq!(service.change(&db, &desk, || panic!("saved from the screen")), Ok(true));
        assert_eq!(on(&fake).len(), 2);

        fake.0.lock().unwrap().pop();
        assert!(!service.view(&db).unwrap().presets[0].available);
        assert_eq!(service.change(&db, &desk, || true), Err(Refusal::NotConnected));
        service.delete_preset(&db, &view.presets[0].id).unwrap();
        assert_eq!(service.view(&db).unwrap().presets.len(), 1);
    }

    #[test]
    fn a_dry_run_changes_nothing() {
        let (service, fake, db) = fixture(true);
        assert!(service.change(&db, &toggle("b", false), || true).is_err());
        assert_eq!(on(&fake).len(), 2);
    }
}
