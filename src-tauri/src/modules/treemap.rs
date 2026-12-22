//! Treemap: answer "where did my disk space go?" (`docs/modules/04-treemap.md`).
//!
//! # The shape of the answer
//!
//! Module spec 04 offers two ways to get a tree to the UI and says to pick one:
//! stream `treemap:node` events, or serve a paginated `get_children(path)`. The
//! recommendation is `get_children`, and that is what this is — there is no
//! streaming path, deliberately, because two ways to build the same picture is
//! two pictures that can disagree.
//!
//! So the work splits in two:
//!
//! - [`scan`] walks a drive once and aggregates every directory's size
//!   bottom-up. What it keeps is **directories only**: one row per folder,
//!   not per file. A drive with two million files has perhaps fifty thousand
//!   folders, so the model stays small enough to hold in memory *and* to write
//!   into SQLite as a per-drive cache.
//! - [`children`] answers one directory at a time. It reads that single
//!   directory from disk for its immediate files (one `read_dir`, microseconds)
//!   and takes each subdirectory's *total* from the aggregate the scan built.
//!   Zooming in is therefore cheap and always shows current file names, while
//!   the big numbers come from the scan.
//!
//! # Four things that would otherwise be lies
//!
//! 1. **Reparse points are drawn but never counted.** A junction pointing at a
//!    40 GB folder would make those bytes appear twice. The walk reports them
//!    (`WalkOptions::report_links`) with a size of zero and never descends, so
//!    the picture shows the link exists without double-counting it.
//! 2. **A directory we cannot read is marked, not zeroed.** A silent zero is a
//!    lie about where space went, and permission-denied folders are ordinary on
//!    Windows. Their size is reported as unknown and the ancestors that contain
//!    them say how many they hide.
//! 3. **Sizes are logical, not on-disk.** NTFS compression and sparse files make
//!    the two differ, sometimes hugely. The scan counts what the files contain
//!    and reports how many of them are compressed, so the UI can say so rather
//!    than quietly disagreeing with the drive's free-space figure.
//! 4. **A cached tree says how old it is.** The header row carries the scan
//!    time; the UI shows it next to the rescan button.
//!
//! # Read-only
//!
//! Nothing in this file writes to the filesystem. `scan` and `children` walk and
//! read directory entries; the only writes are to the app's own SQLite cache.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::core::brain::Brain;
use crate::core::db::{with_db, DbAccess};
use crate::core::error::{CoreError, Result};
use crate::core::module::{ModuleCapabilities, ModuleCategory, ModuleManifest, ToolModule};
use crate::core::path_compare::CanonicalPath;
use crate::core::scanner::CancellationToken;
use crate::core::types::{
    Action, Finding, FindingKind, Justification, ReasonKey, ReasonParam, Recommendation, RiskBucket,
};

/// Module id, also the `module` of every finding [`propose`] makes.
pub const MODULE_ID: &str = "treemap";

/// How many children one `children` call returns before the tail is folded into
/// a single "everything else" row.
///
/// Module spec 04's non-goal is "no file-level rects below 0.1% of view area";
/// 0.1% of a view is at most a thousand rectangles, and past a few hundred a
/// treemap is a texture rather than a picture. Whatever is left is returned as
/// one aggregate row so the rectangles still add up to the parent.
pub const MAX_CHILDREN: usize = 400;

/// What a file is, for colouring.
///
/// Extension-based, which is what a treemap needs: the question is "what kind of
/// thing is eating the disk", and that is answered well enough by the name. No
/// file is opened to decide this — the scan stays read-only, including
/// last-access times.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    /// A folder.
    Directory,
    /// Films and clips.
    Video,
    /// Photos and graphics.
    Image,
    /// Music and recordings.
    Audio,
    /// Zip, 7z, iso, and friends.
    Archive,
    /// Source code and text.
    Code,
    /// Windows, programs, drivers, page and hibernation files.
    System,
    /// Everything else, documents included.
    Other,
}

/// How many colour classes a file can have: every [`Category`] but `Directory`.
pub const FILE_CATEGORIES: usize = 7;

/// Bytes per file category below a folder, indexed by [`Category::index`].
pub type CategoryBytes = [u64; FILE_CATEGORIES];

impl Category {
    /// The file categories, in [`Category::index`] order.
    pub const FILES: [Self; FILE_CATEGORIES] = [
        Self::Video,
        Self::Image,
        Self::Audio,
        Self::Archive,
        Self::Code,
        Self::System,
        Self::Other,
    ];

    /// Slot in a [`CategoryBytes`]. `Directory` has none and shares `Other`'s,
    /// which no caller relies on: only files are ever counted.
    pub fn index(self) -> usize {
        match self {
            Self::Video => 0,
            Self::Image => 1,
            Self::Audio => 2,
            Self::Archive => 3,
            Self::Code => 4,
            Self::System => 5,
            Self::Directory | Self::Other => 6,
        }
    }

    /// Classify by extension.
    pub fn of(path: &Path) -> Self {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return Self::Other;
        };
        let ext = ext.to_ascii_lowercase();
        match ext.as_str() {
            // `.ts` is both a transport stream and TypeScript. Code wins: this
            // app's users are far likelier to have a repository than a raw DVB
            // capture, and a mislabelled colour is a smaller lie than a
            // mislabelled one in the other direction would be for a developer
            // looking at their own disk.
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"
            | "vob" => Self::Video,
            "jpg" | "jpeg" | "png" | "gif" | "bmp" | "tif" | "tiff" | "webp" | "heic" | "raw"
            | "cr2" | "nef" | "svg" | "ico" | "psd" => Self::Image,
            "mp3" | "flac" | "wav" | "aac" | "ogg" | "wma" | "m4a" | "opus" | "aiff" => Self::Audio,
            "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "iso" | "cab" | "wim" | "vhd"
            | "vhdx" => Self::Archive,
            "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "java" | "c" | "h" | "cpp" | "hpp"
            | "cs" | "go" | "rb" | "php" | "swift" | "kt" | "sh" | "ps1" | "json" | "toml"
            | "yaml" | "yml" | "xml" | "html" | "css" | "sql" | "md" => Self::Code,
            // `.sys` covers pagefile, hiberfil and swapfile, which are usually
            // the biggest single rectangles on a system drive.
            "exe" | "dll" | "msi" | "sys" | "so" | "dylib" | "pdb" | "lib" | "obj" | "appx"
            | "msix" | "bin" | "mui" | "cat" | "manifest" | "etl" | "evtx" | "drv" | "ocx"
            | "efi" => Self::System,
            _ => Self::Other,
        }
    }

    /// The category holding the most bytes, or `None` when nothing was counted.
    pub fn dominant(bytes: &CategoryBytes) -> Option<Self> {
        let (slot, most) = bytes
            .iter()
            .enumerate()
            .max_by_key(|(slot, value)| (**value, std::cmp::Reverse(*slot)))?;
        (*most > 0).then(|| Self::FILES[slot])
    }
}

/* -------------------------------------------------------------------------
 * The aggregate tree
 * ---------------------------------------------------------------------- */

/// One directory's aggregated numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirAggregate {
    /// Absolute path of the directory.
    pub path: PathBuf,
    /// Everything beneath it, including its own files.
    pub total_bytes: u64,
    /// Just the files directly inside it.
    pub own_bytes: u64,
    /// Files beneath it, at every depth.
    pub file_count: u64,
    /// Directories beneath it, at every depth.
    pub dir_count: u64,
    /// Whether this directory itself could be listed.
    ///
    /// `false` means its size is a floor rather than a figure — see
    /// [`DirAggregate::sized`].
    pub readable: bool,
    /// Directories beneath it that could not be listed.
    pub unreadable_below: u64,
    /// NTFS-compressed files beneath it, so the UI can note that the logical
    /// figure is larger than the space actually used.
    pub compressed_below: u64,
    /// Bytes per file category beneath it, indexed by [`Category::index`].
    /// All zero for a cache written before the categories were counted.
    #[serde(default)]
    pub category_bytes: CategoryBytes,
}

impl DirAggregate {
    /// A readable directory with nothing counted yet.
    fn empty(path: PathBuf) -> Self {
        Self {
            path,
            total_bytes: 0,
            own_bytes: 0,
            file_count: 0,
            dir_count: 0,
            readable: true,
            unreadable_below: 0,
            compressed_below: 0,
            category_bytes: [0; FILE_CATEGORIES],
        }
    }

    /// Whether `total_bytes` is the whole truth.
    ///
    /// A directory with unreadable descendants holds at least this much and
    /// possibly more. The UI must never present a floor as a total.
    pub fn sized(&self) -> bool {
        self.readable && self.unreadable_below == 0
    }
}

/// What one scan of a drive produced.
#[derive(Debug, Clone, Default)]
pub struct TreeScan {
    /// Root that was walked, e.g. `C:\`.
    pub root: PathBuf,
    /// Every directory, root first.
    pub dirs: Vec<DirAggregate>,
    /// Reparse points seen and deliberately not counted.
    pub links: Vec<PathBuf>,
    /// Directories the walk could not list.
    pub unreadable: Vec<PathBuf>,
    /// Whether the walk stopped early.
    pub cancelled: bool,
    /// When the walk finished.
    pub scanned_at: DateTime<Utc>,
}

impl TreeScan {
    /// The root's aggregate, when the walk produced one.
    pub fn root_total(&self) -> Option<&DirAggregate> {
        self.dirs.first()
    }
}

/// Progress while a drive is being walked.
#[derive(Debug, Clone)]
pub struct TreeProgress<'a> {
    /// Files and folders seen so far.
    pub entries: u64,
    /// Bytes counted so far.
    pub bytes: u64,
    /// A folder the walk is reading now.
    pub current_path: &'a Path,
}

/// Threads reading directories at once.
///
/// The walk waits on the disk and the filesystem, not the CPU, so more threads
/// than cores keep more directory reads in flight. Measured on a 2.4 M-file,
/// 429 k-folder system drive, release build, warm cache
/// (`tests/treemap_perf.rs::real_drive_scan_time`): the one-thread shared walker
/// took 178 s, this takes 19 s.
const WALK_THREADS: usize = 16;

/// How often the progress callback hears from a running walk.
const PROGRESS_TICK: std::time::Duration = std::time::Duration::from_millis(100);

/// One directory as a walk thread finished it.
struct Visited {
    slot: usize,
    parent: Option<usize>,
    depth: u32,
    aggregate: DirAggregate,
}

/// What the walk threads share.
struct Walk<'a> {
    cancel: &'a CancellationToken,
    /// Next directory slot. A child's slot is taken while its parent is being
    /// read, so every child's slot is larger than its parent's.
    next_slot: AtomicUsize,
    visited: Mutex<Vec<Visited>>,
    links: Mutex<Vec<PathBuf>>,
    unreadable: Mutex<Vec<PathBuf>>,
    cancelled: AtomicBool,
    entries: AtomicU64,
    bytes: AtomicU64,
    current: Mutex<PathBuf>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // A panicking walk thread leaves plain data behind, still worth reading.
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Walk<'_> {
    /// Read one directory, queue its subdirectories, and record its own files.
    fn visit<'s>(
        &'s self,
        scope: &rayon::Scope<'s>,
        dir: PathBuf,
        slot: usize,
        parent: Option<usize>,
        depth: u32,
    ) {
        if self.cancel.is_cancelled() {
            self.cancelled.store(true, Ordering::Relaxed);
            return;
        }
        let mut aggregate = DirAggregate::empty(dir.clone());
        let mut seen = 1u64;
        match std::fs::read_dir(&dir) {
            Ok(listing) => {
                for entry in listing.flatten() {
                    if self.cancel.is_cancelled() {
                        self.cancelled.store(true, Ordering::Relaxed);
                        break;
                    }
                    // Answered from the listing Windows already returned, and it
                    // does not follow a reparse point (`core::scanner` header).
                    let Ok(meta) = entry.metadata() else {
                        // Named but not describable: a hole, never a silent zero.
                        aggregate.unreadable_below += 1;
                        locked(&self.unreadable).push(entry.path());
                        continue;
                    };
                    // A reparse point is listed but never followed or counted:
                    // its bytes live wherever its target lives, and following one
                    // can loop back up the tree.
                    if meta.file_type().is_symlink() {
                        locked(&self.links).push(entry.path());
                        continue;
                    }
                    if meta.is_dir() {
                        let child = self.next_slot.fetch_add(1, Ordering::Relaxed);
                        let path = entry.path();
                        scope.spawn(move |scope| {
                            self.visit(scope, path, child, Some(slot), depth + 1);
                        });
                        continue;
                    }
                    seen += 1;
                    let size = meta.len();
                    aggregate.own_bytes = aggregate.own_bytes.saturating_add(size);
                    aggregate.file_count += 1;
                    if is_compressed(&meta) {
                        aggregate.compressed_below += 1;
                    }
                    let bucket = &mut aggregate.category_bytes[Category::of(&entry.path()).index()];
                    *bucket = bucket.saturating_add(size);
                }
            }
            Err(_) => {
                // Permission denied, or gone since its parent listed it. Marked,
                // so its size reads as a floor rather than a zero.
                aggregate.readable = false;
                locked(&self.unreadable).push(dir);
            }
        }
        aggregate.total_bytes = aggregate.own_bytes;
        self.entries.fetch_add(seen, Ordering::Relaxed);
        self.bytes.fetch_add(aggregate.own_bytes, Ordering::Relaxed);
        if let Ok(mut current) = self.current.try_lock() {
            current.clone_from(&aggregate.path);
        }
        locked(&self.visited).push(Visited {
            slot,
            parent,
            depth,
            aggregate,
        });
    }
}

/// Whether the listing says this file is compressed or sparse.
#[cfg(windows)]
fn is_compressed(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_COMPRESSED: u32 = 0x0000_0800;
    const FILE_ATTRIBUTE_SPARSE_FILE: u32 = 0x0000_0200;
    metadata.file_attributes() & (FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_SPARSE_FILE) != 0
}

#[cfg(not(windows))]
fn is_compressed(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// Walk `root` and aggregate every directory's size bottom-up.
///
/// Read-only. Never follows a reparse point and never descends outside `root`.
/// Directories are read on [`WALK_THREADS`] threads at once; `progress` is
/// called on the calling thread every [`PROGRESS_TICK`] and once at the end.
///
/// Sizes come from the directory listing, never a per-file stat: the listing's
/// copy can lag a file written moments ago, which costs a rectangle a few
/// pixels until the next scan and is what makes a whole drive affordable
/// (`core::scanner`'s header has the measurement).
pub fn scan(
    root: &Path,
    cancel: &CancellationToken,
    mut progress: Option<&mut dyn FnMut(&TreeProgress<'_>)>,
) -> TreeScan {
    let mut tree = TreeScan {
        root: root.to_path_buf(),
        scanned_at: Utc::now(),
        ..TreeScan::default()
    };
    if !root.exists() {
        // Nothing to map is not an error; the tree is simply empty.
        return tree;
    }

    let walk = Walk {
        cancel,
        next_slot: AtomicUsize::new(1),
        visited: Mutex::new(Vec::new()),
        links: Mutex::new(Vec::new()),
        unreadable: Mutex::new(Vec::new()),
        cancelled: AtomicBool::new(cancel.is_cancelled()),
        entries: AtomicU64::new(0),
        bytes: AtomicU64::new(0),
        current: Mutex::new(root.to_path_buf()),
    };
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(WALK_THREADS)
        .thread_name(|n| format!("treemap-walk-{n}"))
        .build();

    let mut last_reported = 0u64;
    let mut report = |walk: &Walk<'_>, sink: &mut dyn FnMut(&TreeProgress<'_>)| {
        let entries = walk.entries.load(Ordering::Relaxed);
        if entries == last_reported {
            return;
        }
        last_reported = entries;
        let current = locked(&walk.current).clone();
        sink(&TreeProgress {
            entries,
            bytes: walk.bytes.load(Ordering::Relaxed),
            current_path: &current,
        });
    };

    std::thread::scope(|threads| {
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let walk = &walk;
        threads.spawn(move || {
            match &pool {
                Ok(pool) => pool.scope(|scope| walk.visit(scope, root.to_path_buf(), 0, None, 0)),
                // No dedicated pool (out of threads): the shared one still walks.
                Err(_) => rayon::scope(|scope| walk.visit(scope, root.to_path_buf(), 0, None, 0)),
            }
            drop(done_tx);
        });
        while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
            done_rx.recv_timeout(PROGRESS_TICK)
        {
            if let Some(sink) = progress.as_deref_mut() {
                report(walk, sink);
            }
        }
    });
    if let Some(sink) = progress {
        report(&walk, sink);
    }

    let mut visited = walk
        .visited
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Slot order is root first and every parent before its children, whatever
    // order the threads finished in. Slots a cancelled walk never reached are
    // left out, so their parent shows them unsized rather than empty.
    visited.sort_unstable_by_key(|v| v.slot);
    let mut index = vec![usize::MAX; walk.next_slot.load(Ordering::Relaxed)];
    for (position, v) in visited.iter().enumerate() {
        index[v.slot] = position;
    }
    let parents: Vec<Option<usize>> = visited
        .iter()
        .map(|v| v.parent.map(|p| index[p]))
        .collect();
    let depths: Vec<u32> = visited.iter().map(|v| v.depth).collect();
    let mut dirs: Vec<DirAggregate> = visited.into_iter().map(|v| v.aggregate).collect();
    aggregate_bottom_up(&mut dirs, &parents, &depths);

    let mut links = walk
        .links
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut unreadable = walk
        .unreadable
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    links.sort();
    unreadable.sort();

    tree.dirs = dirs;
    tree.links = links;
    tree.unreadable = unreadable;
    tree.cancelled = walk.cancelled.load(Ordering::Relaxed) || cancel.is_cancelled();
    tree.scanned_at = Utc::now();
    tree
}

/// The comparison key for a whole directory path.
///
/// Used by the oracles and the cache, which look one arbitrary path up at a
/// time.
fn key_of(path: &Path) -> String {
    // `lexical` rather than `resolved`: resolving would be a syscall per lookup.
    // The walk hands back paths it built itself by joining onto one root, so
    // they are already one consistent spelling; the canonicalisation that
    // matters (case, separators, trailing dots) is what `lexical` does.
    CanonicalPath::lexical(path).key()
}

/// Roll every directory's numbers into its parent, deepest first.
///
/// Ordering by depth rather than trusting the walk order: a node's parent is
/// created before it, but "created before" is not "shallower than" for a node
/// the walk filled in on demand. Sorting by depth makes the pass correct
/// whatever order the arena ended up in — and it is the aggregation the module
/// spec calls bottom-up, done in one linear sweep rather than by recursion.
fn aggregate_bottom_up(dirs: &mut [DirAggregate], parents: &[Option<usize>], depths: &[u32]) {
    let mut order: Vec<usize> = (0..dirs.len()).collect();
    order.sort_by_key(|slot| std::cmp::Reverse(depths[*slot]));

    for slot in order {
        let Some(parent) = parents[slot] else { continue };
        let (total, files, dirs_below, unreadable, compressed, readable, categories) = {
            let node = &dirs[slot];
            (
                node.total_bytes,
                node.file_count,
                node.dir_count,
                node.unreadable_below,
                node.compressed_below,
                node.readable,
                node.category_bytes,
            )
        };
        let up = &mut dirs[parent];
        for (sum, add) in up.category_bytes.iter_mut().zip(categories) {
            *sum = sum.saturating_add(add);
        }
        up.total_bytes = up.total_bytes.saturating_add(total);
        up.file_count += files;
        up.dir_count += dirs_below + 1;
        up.compressed_below += compressed;
        // A folder we could not open counts once as a hole, and every hole below
        // it is already counted in `unreadable_below`.
        up.unreadable_below += unreadable + u64::from(!readable);
    }
}

/* -------------------------------------------------------------------------
 * Serving one directory at a time
 * ---------------------------------------------------------------------- */

/// One rectangle the UI will draw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeChild {
    /// Absolute path, or an empty string for the aggregate tail row.
    pub path: PathBuf,
    /// What to label it.
    pub name: String,
    /// Bytes. For a directory this is its aggregated total.
    pub size_bytes: u64,
    /// Whether `size_bytes` is the whole truth, or a floor because something
    /// below could not be read.
    pub sized: bool,
    /// Whether it can be zoomed into.
    pub is_dir: bool,
    /// Whether it is a reparse point, drawn but never counted.
    pub is_link: bool,
    /// Colour class.
    pub category: Category,
    /// How many items this row stands for. `1` except for the folded tail.
    pub item_count: u64,
    /// Last-modified time of a plain file when the map read it; the snapshot a
    /// tag carries to `treemap_propose` (K-028). `None` for anything else.
    #[serde(default)]
    pub modified: Option<DateTime<Utc>>,
    /// Files it stands for: everything below a folder, `1` for a file.
    #[serde(default)]
    pub file_count: u64,
    /// A folder's biggest category by bytes, for its colour; `None` for files,
    /// links, and folders the cache has no breakdown for.
    #[serde(default)]
    pub dominant: Option<Category>,
}

/// Bytes of one category below a folder, for the legend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategorySize {
    /// Which category.
    pub category: Category,
    /// How many bytes of it.
    pub bytes: u64,
}

/// A breakdown as legend rows: non-empty categories, largest first.
pub fn category_sizes(bytes: &CategoryBytes) -> Vec<CategorySize> {
    let mut rows: Vec<CategorySize> = Category::FILES
        .iter()
        .zip(bytes)
        .filter(|(_, bytes)| **bytes > 0)
        .map(|(category, bytes)| CategorySize {
            category: *category,
            bytes: *bytes,
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.bytes));
    rows
}

/// What `children` hands the UI for one directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeLevel {
    /// The directory this level describes.
    pub path: PathBuf,
    /// Its aggregated total, when a scan has produced one.
    pub total_bytes: u64,
    /// Whether that total is the whole truth.
    pub sized: bool,
    /// Whether this directory itself could be listed just now.
    pub readable: bool,
    /// Rows to draw, largest first.
    pub children: Vec<TreeChild>,
    /// Rows folded into the tail row, if any.
    pub folded: u64,
    /// Directories below this one that could not be listed.
    pub unreadable_below: u64,
    /// Compressed or sparse files below this one; their logical size is larger
    /// than the space they occupy.
    pub compressed_below: u64,
    /// Files below this one, at every depth.
    pub file_count: u64,
    /// Bytes per category below this one, largest first.
    pub category_bytes: Vec<CategorySize>,
    /// Breadcrumb from the scan root down to here, root first.
    pub breadcrumb: Vec<PathBuf>,
}

/// Directory totals the level builder can consult.
///
/// A trait so the same code serves a freshly-scanned tree held in memory and one
/// read back out of the cache, without either learning about the other.
pub trait SizeOracle {
    /// The aggregate for `path`, when the last scan covered it.
    fn aggregate(&self, path: &Path) -> Option<DirAggregate>;
}

/// The in-memory tree a scan just produced.
#[derive(Debug, Default)]
pub struct MemoryOracle {
    by_key: HashMap<String, DirAggregate>,
}

impl MemoryOracle {
    /// Index a scan for lookup.
    pub fn new(scan: &TreeScan) -> Self {
        Self {
            by_key: scan
                .dirs
                .iter()
                .map(|dir| (key_of(&dir.path), dir.clone()))
                .collect(),
        }
    }

    /// How many directories it knows about.
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Whether it knows about nothing.
    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }
}

impl SizeOracle for MemoryOracle {
    fn aggregate(&self, path: &Path) -> Option<DirAggregate> {
        self.by_key.get(&key_of(path)).cloned()
    }
}

/// Build the level for one directory.
///
/// Reads exactly one directory from disk — its immediate entries — and takes
/// every subdirectory's total from `oracle`. A subdirectory the oracle has never
/// heard of is reported with `sized: false` rather than a zero, because a zero
/// would be a claim and this is an absence.
pub fn children(path: &Path, root: &Path, oracle: &dyn SizeOracle) -> Result<TreeLevel> {
    let here = oracle.aggregate(path);
    let mut rows: Vec<TreeChild> = Vec::new();
    let mut readable = true;

    match std::fs::read_dir(path) {
        Ok(entries) => {
            for entry in entries.flatten() {
                let child = entry.path();
                let Ok(meta) = entry.metadata().or_else(|_| std::fs::symlink_metadata(&child))
                else {
                    continue;
                };
                let is_link = meta.file_type().is_symlink();
                let name = entry.file_name().to_string_lossy().into_owned();

                if is_link {
                    rows.push(TreeChild {
                        path: child,
                        name,
                        size_bytes: 0,
                        sized: true,
                        is_dir: meta.is_dir(),
                        is_link: true,
                        category: Category::Other,
                        item_count: 1,
                        modified: None,
                        file_count: 0,
                        dominant: None,
                    });
                } else if meta.is_dir() {
                    let aggregate = oracle.aggregate(&child);
                    rows.push(TreeChild {
                        path: child,
                        name,
                        size_bytes: aggregate.as_ref().map_or(0, |a| a.total_bytes),
                        sized: aggregate.as_ref().is_some_and(DirAggregate::sized),
                        is_dir: true,
                        is_link: false,
                        category: Category::Directory,
                        item_count: 1,
                        modified: None,
                        file_count: aggregate.as_ref().map_or(0, |a| a.file_count),
                        dominant: aggregate
                            .as_ref()
                            .and_then(|a| Category::dominant(&a.category_bytes)),
                    });
                } else {
                    let category = Category::of(&child);
                    rows.push(TreeChild {
                        path: child,
                        name,
                        size_bytes: meta.len(),
                        sized: true,
                        is_dir: false,
                        is_link: false,
                        category,
                        item_count: 1,
                        modified: meta.modified().ok().map(DateTime::<Utc>::from),
                        file_count: 1,
                        dominant: None,
                    });
                }
            }
        }
        Err(err) => {
            // Permission denied on a folder is ordinary on Windows and is not an
            // error the UI should show as a failure — it is a fact about the
            // folder, and the level says so.
            tracing::debug!(path = %path.display(), error = %err, "directory could not be listed");
            readable = false;
        }
    }

    rows.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes).then(a.name.cmp(&b.name)));

    let mut folded = 0u64;
    if rows.len() > MAX_CHILDREN {
        let tail: Vec<TreeChild> = rows.split_off(MAX_CHILDREN);
        folded = tail.len() as u64;
        let bytes: u64 = tail.iter().map(|row| row.size_bytes).sum();
        // The tail is still drawn, as one rectangle, so the children continue to
        // add up to the parent. Dropping it would leave a hole the user reads as
        // free space.
        //
        // `sized` is the *conjunction* of the rows it stands for, not `true`.
        // Hardcoding `true` claimed the folded total was the whole truth even
        // when some of the folded rows were floors — which is reachable on any
        // cancelled scan, and `treemap_scan` deliberately caches and serves
        // those (security review M20). One unsized row in the tail makes the
        // tail unsized, exactly as `DirAggregate::sized` treats one unreadable
        // descendant.
        rows.push(TreeChild {
            path: PathBuf::new(),
            name: format!("… {folded} smaller items"),
            size_bytes: bytes,
            sized: tail.iter().all(|row| row.sized),
            is_dir: false,
            is_link: false,
            category: Category::Other,
            item_count: folded,
            modified: None,
            file_count: tail.iter().map(|row| row.file_count).sum(),
            dominant: None,
        });
    }

    let listed_files: u64 = rows.iter().map(|row| row.file_count).sum();
    Ok(TreeLevel {
        path: path.to_path_buf(),
        total_bytes: here.as_ref().map_or_else(
            || rows.iter().map(|row| row.size_bytes).sum(),
            |a| a.total_bytes,
        ),
        sized: here.as_ref().is_some_and(DirAggregate::sized),
        readable,
        children: rows,
        folded,
        unreadable_below: here.as_ref().map_or(0, |a| a.unreadable_below),
        compressed_below: here.as_ref().map_or(0, |a| a.compressed_below),
        file_count: here
            .as_ref()
            .map_or(listed_files, |a| a.file_count),
        category_bytes: here
            .as_ref()
            .map_or_else(Vec::new, |a| category_sizes(&a.category_bytes)),
        breadcrumb: breadcrumb(path, root),
    })
}

/// Root-first list of ancestors from `root` down to `path`.
fn breadcrumb(path: &Path, root: &Path) -> Vec<PathBuf> {
    let mut crumbs = Vec::new();
    let mut current = Some(path);
    while let Some(here) = current {
        crumbs.push(here.to_path_buf());
        if crate::core::path_compare::same_path(here, root) {
            break;
        }
        current = here.parent();
    }
    crumbs.reverse();
    crumbs
}

/* -------------------------------------------------------------------------
 * The per-drive cache
 * ---------------------------------------------------------------------- */

/// The header row of a cached scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedScan {
    /// The drive root that was scanned.
    pub root: PathBuf,
    /// When.
    pub scanned_at: DateTime<Utc>,
    /// Total bytes found under it.
    pub total_bytes: u64,
    /// Files found.
    pub file_count: u64,
    /// Directories found.
    pub dir_count: u64,
    /// Directories that could not be listed.
    pub unreadable_dirs: u64,
    /// Whether the walk finished. A cancelled walk is stored so the partial
    /// picture is not thrown away, and flagged so nobody mistakes it for a total.
    pub complete: bool,
}

/// Store a scan, replacing whatever was cached for that root.
///
/// # Errors
/// Returns an error if the cache tables cannot be written.
pub fn save_cache(conn: &Connection, scan: &TreeScan) -> Result<()> {
    let root = key_of(&scan.root);
    // One transaction: a failure part-way rolls back and the previous cache
    // stays, instead of the root being left with no cache or half of one.
    let tx = conn.unchecked_transaction()?;
    let conn = &*tx;
    conn.execute("DELETE FROM treemap_dir WHERE drive = ?1", [&root])?;
    conn.execute("DELETE FROM treemap_scan WHERE drive = ?1", [&root])?;

    let total = scan.root_total();
    conn.execute(
        "INSERT INTO treemap_scan
            (drive, root_path, scanned_at, total_bytes, file_count, dir_count,
             unreadable_dirs, complete)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            &root,
            scan.root.to_string_lossy(),
            scan.scanned_at.to_rfc3339(),
            total.map_or(0, |t| t.total_bytes) as i64,
            total.map_or(0, |t| t.file_count) as i64,
            total.map_or(0, |t| t.dir_count) as i64,
            scan.unreadable.len() as i64,
            i64::from(!scan.cancelled),
        ],
    )?;

    let mut insert = conn.prepare(
        "INSERT INTO treemap_dir
            (drive, path, total_bytes, own_bytes, file_count, dir_count,
             readable, unreadable_below, compressed_below, category_bytes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )?;
    for dir in &scan.dirs {
        insert.execute(rusqlite::params![
            &root,
            key_of(&dir.path),
            dir.total_bytes as i64,
            dir.own_bytes as i64,
            dir.file_count as i64,
            dir.dir_count as i64,
            i64::from(dir.readable),
            dir.unreadable_below as i64,
            dir.compressed_below as i64,
            encode_categories(&dir.category_bytes),
        ])?;
    }
    drop(insert);
    tx.commit()?;
    Ok(())
}

/// A breakdown as the cache stores it: comma-separated, in index order.
fn encode_categories(bytes: &CategoryBytes) -> String {
    bytes
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// The stored breakdown; anything malformed (a row written before categories
/// were counted is the empty string) reads as "no breakdown", never a guess.
fn decode_categories(text: &str) -> CategoryBytes {
    let mut out = [0; FILE_CATEGORIES];
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() != FILE_CATEGORIES {
        return out;
    }
    for (slot, part) in out.iter_mut().zip(parts) {
        match part.parse() {
            Ok(value) => *slot = value,
            Err(_) => return [0; FILE_CATEGORIES],
        }
    }
    out
}

/// The cached header for a root, when there is one.
///
/// # Errors
/// Returns an error if the cache table cannot be read.
pub fn cached_scan(conn: &Connection, root: &Path) -> Result<Option<CachedScan>> {
    let row = conn
        .query_row(
            "SELECT root_path, scanned_at, total_bytes, file_count, dir_count,
                    unreadable_dirs, complete
             FROM treemap_scan WHERE drive = ?1",
            [key_of(root)],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            },
        )
        .optional()?;

    let Some((root_path, scanned_at, total, files, dirs, unreadable, complete)) = row else {
        return Ok(None);
    };
    let scanned_at = DateTime::parse_from_rfc3339(&scanned_at)
        .map_err(|err| CoreError::Quarantine(format!("unreadable cache timestamp: {err}")))?
        .with_timezone(&Utc);

    Ok(Some(CachedScan {
        root: PathBuf::from(root_path),
        scanned_at,
        total_bytes: total.max(0) as u64,
        file_count: files.max(0) as u64,
        dir_count: dirs.max(0) as u64,
        unreadable_dirs: unreadable.max(0) as u64,
        complete: complete != 0,
    }))
}

/// A [`SizeOracle`] backed by the SQLite cache.
pub struct CacheOracle<'a> {
    db: &'a dyn DbAccess,
    drive: String,
}

impl<'a> CacheOracle<'a> {
    /// Read totals for `root`'s cached scan.
    /// The connection is locked per lookup, so a long `children` walk never
    /// holds it for its whole run (#37).
    pub fn new(db: &'a dyn DbAccess, root: &Path) -> Self {
        Self {
            db,
            drive: key_of(root),
        }
    }
}

impl SizeOracle for CacheOracle<'_> {
    fn aggregate(&self, path: &Path) -> Option<DirAggregate> {
        with_db(self.db, |conn| {
            Ok(conn.query_row(
                "SELECT total_bytes, own_bytes, file_count, dir_count, readable,
                        unreadable_below, compressed_below, category_bytes
                 FROM treemap_dir WHERE drive = ?1 AND path = ?2",
                rusqlite::params![&self.drive, key_of(path)],
                |row| {
                    Ok(DirAggregate {
                        path: path.to_path_buf(),
                        total_bytes: row.get::<_, i64>(0)?.max(0) as u64,
                        own_bytes: row.get::<_, i64>(1)?.max(0) as u64,
                        file_count: row.get::<_, i64>(2)?.max(0) as u64,
                        dir_count: row.get::<_, i64>(3)?.max(0) as u64,
                        readable: row.get::<_, i64>(4)? != 0,
                        unreadable_below: row.get::<_, i64>(5)?.max(0) as u64,
                        compressed_below: row.get::<_, i64>(6)?.max(0) as u64,
                        category_bytes: decode_categories(&row.get::<_, String>(7)?),
                    })
                },
            )
            .optional()?)
        })
        .ok()
        .flatten()
    }
}

/* -------------------------------------------------------------------------
 * Tagging (C13, K-028)
 * ---------------------------------------------------------------------- */

/// The user picked the file by hand, so the opinion is theirs, not ours.
const TAGGED_CONFIDENCE: u8 = 100;

/// A tagged path the backend would not turn into an action, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaggedRefusal {
    /// The path as the UI sent it.
    pub path: PathBuf,
    /// Plain-language fallback.
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_key: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub reason_params: BTreeMap<String, ReasonParam>,
}

/// One tagged file as the map showed it: the snapshot the move is checked against.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaggedItem {
    /// Absolute path.
    pub path: PathBuf,
    /// Size the map showed.
    pub size_bytes: u64,
    /// Last-modified time the map showed.
    pub modified: Option<DateTime<Utc>>,
}

/// What [`propose`] made of a tagged list.
#[derive(Debug, Clone, Default)]
pub struct TaggedProposal {
    /// One per accepted file.
    pub findings: Vec<Finding>,
    /// One `Quarantine` recommendation per finding.
    pub recommendations: Vec<Recommendation>,
    /// Paths that were refused, in the order they arrived.
    pub refused: Vec<TaggedRefusal>,
}

/// Turn the paths the user tagged on the disk map into quarantine proposals.
///
/// The UI is not trusted: a protected path, anything that is not a plain file
/// (folders, links, missing paths), a file that no longer matches the size and
/// modified time the map showed, and duplicates are refused here, in code, and
/// reported back. Reads metadata only; nothing moves until `execute`.
pub fn propose(items: &[TaggedItem], brain: &Brain) -> TaggedProposal {
    let mut out = TaggedProposal::default();
    let mut seen = std::collections::HashSet::new();
    for item in items {
        let path = &item.path;
        if !seen.insert(path.clone()) {
            continue;
        }
        match tagged_file(item, brain) {
            Ok((finding, recommendation)) => {
                out.findings.push(finding);
                out.recommendations.push(recommendation);
            }
            Err((reason, key)) => {
                let (reason_key, reason_params) =
                    key.map_or_else(Default::default, |key| (Some(key.key), key.params));
                out.refused.push(TaggedRefusal {
                    path: path.clone(),
                    reason,
                    reason_key,
                    reason_params,
                });
            }
        }
    }
    out
}

fn tagged_file(
    item: &TaggedItem,
    brain: &Brain,
) -> std::result::Result<(Finding, Recommendation), (String, Option<ReasonKey>)> {
    let path = item.path.as_path();
    if let Some(refusal) = brain.path_refusal(path) {
        return Err((refusal.reason, refusal.reason_key));
    }
    // Same check gate 4 runs, against the values the map showed, not today's.
    if let Some((reason, key)) = tagged_file_refusal(path, item.size_bytes, item.modified) {
        return Err((reason, Some(key)));
    }
    let mut finding = Finding::new(MODULE_ID, path, FindingKind::File);
    finding.size_bytes = item.size_bytes;
    finding.modified = item.modified;
    let recommendation = Recommendation::new(
        vec![finding.id],
        RiskBucket::NeedsReview,
        TAGGED_CONFIDENCE,
        Action::Quarantine,
        "You tagged this file on the disk map.",
        item.size_bytes,
        Justification::UserTagged {
            size_bytes: item.size_bytes,
            modified: item.modified,
        },
    )
    .map_err(|err| (err.to_string(), None))?
    .with_reason_key(Some(ReasonKey::plain("treemap.tagged")));
    Ok((finding, recommendation))
}

/// Files sitting directly on a drive (or share) root, such as `C:\bootmgr`, are
/// never taggable: moving one can leave Windows unable to start, and then
/// WinKnife cannot run to restore it (K-029). Tagging-only rule; the global
/// protected list is unchanged. The resolved path is checked too, so `..` or a
/// junction cannot route around it.
fn drive_root_refusal(path: &Path) -> Option<String> {
    let resolved = std::fs::canonicalize(path).ok();
    let lexical = lexically_normal(path);
    let on_root = [path, lexical.as_path()]
        .into_iter()
        .chain(resolved.as_deref())
        .any(parent_is_root);
    on_root.then(|| {
        format!(
            "`{}` sits directly on the root of a drive, where Windows keeps its \
             start-up files; files there cannot be tagged",
            path.display()
        )
    })
}

/// Folds `.` and `..` without touching the disk; `canonicalize` fails when a
/// folder named before `..` does not exist, yet Windows still resolves the path.
fn lexically_normal(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(
                    out.components().next_back(),
                    None | Some(Component::Prefix(_) | Component::RootDir)
                ) {
                    out.pop();
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn parent_is_root(path: &Path) -> bool {
    use std::path::Component;
    path.parent().is_some_and(|parent| {
        let mut parts = parent.components().peekable();
        matches!(parts.peek(), Some(Component::Prefix(_)))
            && parts.all(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
    })
}

/// Gate 4 for a tagged file: refuse when it is no longer the file the user saw.
///
/// The reason was "you tagged this file"; that stays true only while it is the
/// same plain file with the same size and modified time.
pub fn tagged_refusal(
    path: &Path,
    size_bytes: u64,
    modified: Option<DateTime<Utc>>,
) -> Option<String> {
    tagged_file_refusal(path, size_bytes, modified).map(|(reason, _)| format!("skipped: {reason}"))
}

fn tagged_file_refusal(
    path: &Path,
    size_bytes: u64,
    modified: Option<DateTime<Utc>>,
) -> Option<(String, ReasonKey)> {
    let key = |name| ReasonKey::plain(name).with("path", path.display().to_string());
    if let Some(reason) = drive_root_refusal(path) {
        return Some((reason, key("treemap.refusal.driveRoot")));
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Some((
            format!("`{}` is no longer there to move", path.display()),
            key("treemap.refusal.missing"),
        ));
    };
    if !meta.file_type().is_file() {
        return Some((
            format!("`{}` is no longer a plain file", path.display()),
            key("treemap.refusal.notPlainFile"),
        ));
    }
    let now = meta.modified().ok().map(DateTime::<Utc>::from);
    if meta.len() != size_bytes || now != modified {
        return Some((
            format!(
                "`{}` changed after it was tagged, so it may no longer be what you meant to remove",
                path.display()
            ),
            key("treemap.refusal.changed"),
        ));
    }
    None
}

/* -------------------------------------------------------------------------
 * Module registration
 * ---------------------------------------------------------------------- */

/// The treemap tool.
///
/// A treemap answers a question and has no opinions of its own: there is no
/// `analyze`. It executes only what the user tagged by hand ([`propose`]), and
/// only through the quarantine, so `has_execute` is true (K-028).
#[derive(Debug, Default)]
pub struct TreemapModule;

impl ToolModule for TreemapModule {
    fn id(&self) -> &'static str {
        MODULE_ID
    }

    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: self.id().to_owned(),
            name: "Disk map".to_owned(),
            description: "See where your disk space actually went, folder by folder.".to_owned(),
            icon: "treemap".to_owned(),
            category: ModuleCategory::Files,
            capabilities: ModuleCapabilities {
                has_scan: true,
                has_execute: true,
                has_settings: false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A tree whose sizes are known exactly, so assertions are about the code
    /// and not about whatever the filesystem rounded to.
    ///
    /// ```text
    /// root/            2 000  (a.bin)
    ///   sub/           1 500  (b.bin 1 000 + deeper 500)
    ///     deeper/        500  (c.bin)
    ///   empty/           0
    /// ```
    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("sub/deeper")).expect("dirs");
        fs::create_dir_all(dir.path().join("empty")).expect("dirs");
        fs::write(dir.path().join("a.bin"), vec![b'a'; 2_000]).expect("write");
        fs::write(dir.path().join("sub/b.bin"), vec![b'b'; 1_000]).expect("write");
        fs::write(dir.path().join("sub/deeper/c.bin"), vec![b'c'; 500]).expect("write");
        dir
    }

    fn scan_at(root: &Path) -> TreeScan {
        scan(root, &CancellationToken::new(), None)
    }

    fn aggregate_of<'a>(scan: &'a TreeScan, path: &Path) -> &'a DirAggregate {
        scan.dirs
            .iter()
            .find(|dir| crate::core::path_compare::same_path(&dir.path, path))
            .unwrap_or_else(|| panic!("no aggregate for {}", path.display()))
    }

    /* --- the folded tail row (security review M20) ---------------------- */

    /// An oracle that knows nothing, so every subdirectory comes back unsized.
    #[derive(Debug, Default)]
    struct BlindOracle;

    impl SizeOracle for BlindOracle {
        fn aggregate(&self, _path: &Path) -> Option<DirAggregate> {
            None
        }
    }

    #[test]
    fn a_folded_tail_of_unsized_rows_is_not_claimed_to_be_sized() {
        let dir = tempfile::tempdir().expect("tempdir");
        // More subdirectories than the fold limit, none of which the oracle has
        // an aggregate for. That is exactly the state a cancelled scan leaves,
        // and `treemap_scan` deliberately caches and serves those.
        for index in 0..(MAX_CHILDREN + 20) {
            fs::create_dir_all(dir.path().join(format!("d{index:04}"))).expect("dirs");
        }

        let level = children(dir.path(), dir.path(), &BlindOracle).expect("level");
        let tail = level.children.last().expect("a tail row");

        assert_eq!(level.folded, 20);
        assert_eq!(tail.item_count, 20);
        assert!(
            !tail.sized,
            "the tail stands for rows whose size is unknown; saying `sized` is the \
             silent zero this module rejects everywhere else"
        );
    }

    #[test]
    fn a_folded_tail_of_known_rows_is_still_sized() {
        let dir = tempfile::tempdir().expect("tempdir");
        for index in 0..(MAX_CHILDREN + 5) {
            fs::write(dir.path().join(format!("f{index:04}.bin")), b"x").expect("write");
        }

        let level = children(dir.path(), dir.path(), &BlindOracle).expect("level");
        let tail = level.children.last().expect("a tail row");
        assert_eq!(level.folded, 5);
        assert!(
            tail.sized,
            "files are measured directly, so a tail made only of files is a real total"
        );
    }

    /* --- the arena's keying (security review M21) ----------------------- */

    #[test]
    fn a_deep_chain_is_indexed_once_per_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut deep = dir.path().to_path_buf();
        for level in 0..40 {
            deep.push(format!("d{level:02}"));
        }
        fs::create_dir_all(&deep).expect("dirs");
        fs::write(deep.join("leaf.bin"), vec![b'z'; 700]).expect("write");

        let scan = scan_at(dir.path());

        assert_eq!(
            scan.dirs.len(),
            41,
            "one node per directory plus the root, with no spelling counted twice"
        );
        assert_eq!(scan.root_total().expect("root").total_bytes, 700);
        assert_eq!(scan.root_total().expect("root").dir_count, 40);
        assert_eq!(aggregate_of(&scan, &deep).own_bytes, 700);
    }

    /// A junction that points back up at the root is a loop for any walk
    /// that follows links. This one must not: it ends, lists the junction once
    /// and counts every byte exactly once.
    #[cfg(windows)]
    #[test]
    fn a_junction_loop_back_to_the_root_ends_and_counts_once() {
        let dir = fixture();
        let door = dir.path().join("sub").join("deeper").join("back-to-root");
        assert!(
            crate::core::test_support::make_junction(&door, dir.path()),
            "`mklink /J` needs no privilege, so a failure here is a real one"
        );

        let scan = scan_at(dir.path());
        let root = scan.root_total().expect("root");

        assert_eq!(root.total_bytes, 3_500);
        assert_eq!(root.file_count, 3);
        assert_eq!(scan.links, vec![door]);
        assert_eq!(scan.dirs.len(), 4, "root, sub, sub/deeper, empty");
    }

    #[test]
    fn categories_are_summed_up_the_tree_and_name_the_dominant_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("films/raw")).expect("dirs");
        fs::write(dir.path().join("films/raw/a.mkv"), vec![0; 900]).expect("write");
        fs::write(dir.path().join("films/poster.jpg"), vec![0; 50]).expect("write");
        fs::write(dir.path().join("setup.exe"), vec![0; 200]).expect("write");

        let scan = scan_at(dir.path());
        let root = scan.root_total().expect("root");
        assert_eq!(root.category_bytes[Category::Video.index()], 900);
        assert_eq!(root.category_bytes[Category::Image.index()], 50);
        assert_eq!(root.category_bytes[Category::System.index()], 200);
        assert_eq!(root.category_bytes.iter().sum::<u64>(), root.total_bytes);
        assert_eq!(Category::dominant(&root.category_bytes), Some(Category::Video));

        let level = children(dir.path(), dir.path(), &MemoryOracle::new(&scan)).expect("level");
        let films = level
            .children
            .iter()
            .find(|c| c.name == "films")
            .expect("films");
        assert_eq!(films.dominant, Some(Category::Video));
        assert_eq!(films.file_count, 2);
        assert_eq!(level.file_count, 3);
        assert_eq!(
            level.category_bytes.first().map(|row| row.category),
            Some(Category::Video),
            "the legend is largest first"
        );
    }

    #[test]
    fn nothing_counted_has_no_dominant_category() {
        assert_eq!(Category::dominant(&[0; FILE_CATEGORIES]), None);
    }

    #[test]
    fn a_wide_tree_is_walked_in_full_on_many_threads() {
        // More directories than walk threads, several levels deep, so the
        // parallel walk has to hand work between threads and still add up.
        let dir = tempfile::tempdir().expect("tempdir");
        for a in 0..12 {
            for b in 0..6 {
                let leaf = dir.path().join(format!("a{a}/b{b}/c"));
                fs::create_dir_all(&leaf).expect("dirs");
                fs::write(leaf.join("f.bin"), vec![0; 10]).expect("write");
            }
        }
        let scan = scan_at(dir.path());
        let root = scan.root_total().expect("root");
        assert_eq!(root.total_bytes, 12 * 6 * 10);
        assert_eq!(root.total_bytes, du(dir.path()));
        assert_eq!(root.file_count, 72);
        assert_eq!(root.dir_count, 12 + 72 + 72);
        assert_eq!(scan.dirs.len(), 1 + 12 + 72 + 72);
        assert!(!scan.cancelled);
    }

    #[test]
    fn the_cache_keeps_the_category_breakdown() {
        let mut bytes = [0; FILE_CATEGORIES];
        bytes[Category::Audio.index()] = 7;
        bytes[Category::Other.index()] = u64::MAX;
        assert_eq!(decode_categories(&encode_categories(&bytes)), bytes);
        assert_eq!(decode_categories(""), [0; FILE_CATEGORIES]);
        assert_eq!(decode_categories("1,2,x,4,5,6,7"), [0; FILE_CATEGORIES]);
    }

    /// **The `du`-style oracle module spec 04's acceptance list asks for.**
    ///
    /// Sums the tree independently of the scan — a plain recursive walk with no
    /// arena, no parallelism and no aggregation pass — and demands the same
    /// number. If the bottom-up roll-up ever double-counts or drops a subtree,
    /// this is what says so.
    fn du(path: &Path) -> u64 {
        let mut total = 0;
        let Ok(entries) = fs::read_dir(path) else {
            return 0;
        };
        for entry in entries.flatten() {
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            total += if meta.is_dir() {
                du(&entry.path())
            } else {
                meta.len()
            };
        }
        total
    }

    #[test]
    fn the_root_total_matches_a_du_style_oracle() {
        let dir = fixture();
        let scan = scan_at(dir.path());
        let root = scan.root_total().expect("a root aggregate");

        assert_eq!(root.total_bytes, du(dir.path()));
        assert_eq!(root.total_bytes, 3_500);
        assert_eq!(root.file_count, 3);
        // `sub`, `sub/deeper` and `empty`.
        assert_eq!(root.dir_count, 3);
    }

    #[test]
    fn every_directory_matches_the_oracle_at_its_own_level() {
        let dir = fixture();
        let scan = scan_at(dir.path());

        for aggregate in &scan.dirs {
            assert_eq!(
                aggregate.total_bytes,
                du(&aggregate.path),
                "`{}` disagrees with the oracle",
                aggregate.path.display()
            );
        }
        assert_eq!(aggregate_of(&scan, &dir.path().join("sub")).total_bytes, 1_500);
        assert_eq!(
            aggregate_of(&scan, &dir.path().join("sub/deeper")).total_bytes,
            500
        );
        assert_eq!(aggregate_of(&scan, &dir.path().join("empty")).total_bytes, 0);
    }

    #[test]
    fn own_bytes_counts_only_the_files_directly_inside() {
        let dir = fixture();
        let scan = scan_at(dir.path());
        let root = scan.root_total().expect("root");
        assert_eq!(root.own_bytes, 2_000, "a.bin only");
        assert_eq!(root.total_bytes, 3_500);
        assert_eq!(aggregate_of(&scan, &dir.path().join("sub")).own_bytes, 1_000);
    }

    #[test]
    fn an_empty_directory_is_still_a_node() {
        let dir = fixture();
        let scan = scan_at(dir.path());
        let empty = aggregate_of(&scan, &dir.path().join("empty"));
        assert_eq!(empty.total_bytes, 0);
        assert!(empty.sized(), "zero because it is empty, not because it is unknown");
    }

    #[test]
    fn a_cancelled_scan_says_so() {
        let dir = fixture();
        let cancel = CancellationToken::new();
        cancel.cancel();
        let scan = scan(dir.path(), &cancel, None);
        assert!(scan.cancelled);
    }

    #[test]
    fn progress_is_reported_while_walking() {
        let dir = fixture();
        let mut seen = Vec::new();
        let mut sink = |p: &TreeProgress<'_>| seen.push(p.entries);
        scan(dir.path(), &CancellationToken::new(), Some(&mut sink));
        assert!(!seen.is_empty());
        assert!(seen.windows(2).all(|w| w[1] > w[0]), "counts must climb");
    }

    /// **Module spec 04: junctions are not followed and are counted once.**
    ///
    /// The junction points at a folder full of bytes that live elsewhere in the
    /// same tree. Counting through it would report those bytes twice, and the
    /// root would no longer match the oracle.
    #[cfg(windows)]
    #[test]
    fn a_junction_is_drawn_but_its_target_is_counted_once() {
        let dir = fixture();
        let door = dir.path().join("shortcut-to-sub");
        assert!(
            crate::core::test_support::make_junction(&door, &dir.path().join("sub")),
            "`mklink /J` needs no privilege, so a failure here is a real one"
        );

        let scan = scan_at(dir.path());
        let root = scan.root_total().expect("root");

        assert_eq!(
            root.total_bytes, 3_500,
            "the junction's target must not be counted a second time"
        );
        assert_eq!(root.total_bytes, du(dir.path()));
        assert!(
            scan.links.iter().any(|link| link == &door),
            "the junction must still be visible: {:?}",
            scan.links
        );
        // Compared as *text*, deliberately. `path_compare::same_path` resolves
        // both sides, and a junction resolves to its target — so it would report
        // the junction and `sub` as the same place, which is exactly true and
        // exactly not the question. What is being asserted here is that the
        // junction's own *name* never became a node (standing rule,
        // say why when a comparison stays lexical).
        assert!(
            !scan.dirs.iter().any(|d| d.path == door),
            "the junction's own name must not become a folder with contents of its own"
        );
    }

    #[test]
    fn children_serves_one_level_largest_first() {
        let dir = fixture();
        let scan = scan_at(dir.path());
        let oracle = MemoryOracle::new(&scan);

        let level = children(dir.path(), dir.path(), &oracle).expect("level");
        let names: Vec<_> = level.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["a.bin", "sub", "empty"]);
        assert_eq!(level.children[0].size_bytes, 2_000);
        assert_eq!(level.children[1].size_bytes, 1_500, "aggregated, not own");
        assert_eq!(level.total_bytes, 3_500);
        assert!(level.sized);
        assert_eq!(level.breadcrumb, vec![dir.path().to_path_buf()]);
    }

    #[test]
    fn children_of_a_subdirectory_carry_a_root_first_breadcrumb() {
        let dir = fixture();
        let scan = scan_at(dir.path());
        let oracle = MemoryOracle::new(&scan);

        let level = children(&dir.path().join("sub/deeper"), dir.path(), &oracle).expect("level");
        assert_eq!(
            level.breadcrumb,
            vec![
                dir.path().to_path_buf(),
                dir.path().join("sub"),
                dir.path().join("sub/deeper"),
            ]
        );
    }

    /// A silent zero is a lie about where space went (module spec 04). A folder
    /// the oracle has never heard of is reported as unsized, and the UI has to
    /// render that differently from "empty".
    #[test]
    fn a_directory_the_scan_never_covered_is_unsized_rather_than_zero() {
        let dir = fixture();
        // An oracle that knows nothing at all.
        let oracle = MemoryOracle::default();

        let level = children(dir.path(), dir.path(), &oracle).expect("level");
        let sub = level
            .children
            .iter()
            .find(|c| c.name == "sub")
            .expect("sub is listed");
        assert_eq!(sub.size_bytes, 0);
        assert!(
            !sub.sized,
            "an unknown size must be marked unknown, never presented as empty"
        );
        assert!(
            level
                .children
                .iter()
                .find(|c| c.name == "a.bin")
                .expect("the file is listed")
                .sized,
            "a file's own size is always known"
        );
    }

    #[test]
    fn files_are_categorised_by_extension() {
        assert_eq!(Category::of(Path::new("a.MP4")), Category::Video);
        assert_eq!(Category::of(Path::new("a.jpeg")), Category::Image);
        assert_eq!(Category::of(Path::new("a.flac")), Category::Audio);
        assert_eq!(Category::of(Path::new("a.7z")), Category::Archive);
        assert_eq!(Category::of(Path::new("a.rs")), Category::Code);
        assert_eq!(Category::of(Path::new("a.dll")), Category::System);
        assert_eq!(Category::of(Path::new("pagefile.sys")), Category::System);
        assert_eq!(Category::of(Path::new("a.pdf")), Category::Other);
        assert_eq!(Category::of(Path::new("a.qqq")), Category::Other);
        assert_eq!(Category::of(Path::new("noextension")), Category::Other);
    }

    #[test]
    fn a_long_directory_folds_its_tail_into_one_row_that_still_adds_up() {
        let dir = tempfile::tempdir().expect("tempdir");
        let count = MAX_CHILDREN + 50;
        let mut expected = 0u64;
        for index in 0..count {
            // Descending sizes, so the folded tail is the small end.
            let size = (count - index) as u64;
            fs::write(dir.path().join(format!("f{index:04}.bin")), vec![b'x'; size as usize])
                .expect("write");
            expected += size;
        }

        let scan = scan_at(dir.path());
        let oracle = MemoryOracle::new(&scan);
        let level = children(dir.path(), dir.path(), &oracle).expect("level");

        assert_eq!(level.children.len(), MAX_CHILDREN + 1, "the tail is one row");
        assert_eq!(level.folded, 50);
        let drawn: u64 = level.children.iter().map(|c| c.size_bytes).sum();
        assert_eq!(
            drawn, expected,
            "the rectangles must still add up to the folder, or the map shows a \
             hole the user reads as free space"
        );
        let tail = level.children.last().expect("tail row");
        assert_eq!(tail.item_count, 50);
        assert!(tail.name.contains("50"));
    }

    #[test]
    fn the_cache_round_trips_a_scan() {
        let dir = fixture();
        let conn = crate::core::db::open_in_memory().expect("db");
        let scan = scan_at(dir.path());

        save_cache(&conn, &scan).expect("save");
        let header = cached_scan(&conn, dir.path())
            .expect("read")
            .expect("a cached scan");

        assert_eq!(header.total_bytes, 3_500);
        assert_eq!(header.file_count, 3);
        assert!(header.complete);
        assert_eq!(header.root, dir.path());

        let oracle = CacheOracle::new(&conn, dir.path());
        assert_eq!(
            oracle
                .aggregate(&dir.path().join("sub"))
                .expect("cached sub")
                .total_bytes,
            1_500
        );
    }

    /// Audit A10: a save that fails part-way leaves the previous cache intact
    /// instead of an emptied one.
    #[test]
    fn a_failed_save_keeps_the_previous_cache() {
        let dir = fixture();
        let conn = crate::core::db::open_in_memory().expect("db");
        let good = scan_at(dir.path());
        save_cache(&conn, &good).expect("first");

        let mut broken = good.clone();
        let first = broken.dirs[0].clone();
        // The same primary key twice: the second insert fails, after the old
        // rows were deleted and one new one written.
        broken.dirs = vec![first.clone(), first];
        assert!(save_cache(&conn, &broken).is_err());

        let rows: i64 = conn
            .query_row("SELECT count(*) FROM treemap_dir", [], |row| row.get(0))
            .expect("count");
        assert_eq!(rows as usize, good.dirs.len(), "old rows must survive");
        assert!(cached_scan(&conn, dir.path()).expect("read").is_some());
    }

    #[test]
    fn saving_a_scan_twice_replaces_rather_than_duplicates() {
        let dir = fixture();
        let conn = crate::core::db::open_in_memory().expect("db");
        let scan = scan_at(dir.path());

        save_cache(&conn, &scan).expect("first");
        save_cache(&conn, &scan).expect("second");

        let rows: i64 = conn
            .query_row("SELECT count(*) FROM treemap_dir", [], |row| row.get(0))
            .expect("count");
        assert_eq!(rows as usize, scan.dirs.len());
        let headers: i64 = conn
            .query_row("SELECT count(*) FROM treemap_scan", [], |row| row.get(0))
            .expect("count");
        assert_eq!(headers, 1);
    }

    #[test]
    fn a_root_with_no_cache_reads_as_absent() {
        let conn = crate::core::db::open_in_memory().expect("db");
        assert_eq!(
            cached_scan(&conn, Path::new("Z:\\")).expect("read"),
            None,
            "never scanned is not an error"
        );
    }

    #[test]
    fn a_cached_level_is_served_without_re_walking_the_tree() {
        let dir = fixture();
        let conn = crate::core::db::open_in_memory().expect("db");
        save_cache(&conn, &scan_at(dir.path())).expect("save");

        let level = children(dir.path(), dir.path(), &CacheOracle::new(&conn, dir.path()))
            .expect("level");
        assert_eq!(level.total_bytes, 3_500);
        assert_eq!(
            level
                .children
                .iter()
                .find(|c| c.name == "sub")
                .expect("sub")
                .size_bytes,
            1_500
        );
    }

    #[test]
    fn the_manifest_declares_scan_and_tagged_execute() {
        let manifest = TreemapModule.manifest();
        assert_eq!(manifest.id, "treemap");
        assert!(manifest.capabilities.has_scan);
        assert!(manifest.capabilities.has_execute, "tagged files can be quarantined");
    }

    /// A tag as the map would send it: size and mtime read now, or zeros.
    fn as_tagged(path: &Path) -> TaggedItem {
        let meta = fs::symlink_metadata(path).ok();
        TaggedItem {
            path: path.to_path_buf(),
            size_bytes: meta.as_ref().map_or(0, fs::Metadata::len),
            modified: meta
                .and_then(|m| m.modified().ok())
                .map(DateTime::<Utc>::from),
        }
    }

    fn tag_all(paths: &[&Path]) -> Vec<TaggedItem> {
        paths.iter().map(|p| as_tagged(p)).collect()
    }

    /// Moves a file's mtime back an hour without changing its size.
    fn age_by_an_hour(path: &Path) {
        let then = std::time::SystemTime::now() - std::time::Duration::from_secs(3_600);
        fs::File::options()
            .write(true)
            .open(path)
            .and_then(|f| f.set_modified(then))
            .expect("set mtime");
    }

    #[test]
    fn propose_accepts_files_and_refuses_folders_protected_and_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("big.bin");
        fs::write(&file, vec![0u8; 1_234]).expect("write");
        let folder = dir.path().join("folder");
        fs::create_dir(&folder).expect("mkdir");
        let missing = dir.path().join("gone.bin");
        let guarded = dir.path().join("guarded");
        fs::create_dir(&guarded).expect("mkdir");
        let protected = guarded.join("system.dll");
        fs::write(&protected, b"x").expect("write");

        let brain = Brain::builder()
            .protected_paths(crate::core::brain::ProtectedPaths::from_trees([
                fs::canonicalize(&guarded).expect("canonical"),
            ]))
            .build();
        let out = propose(
            &tag_all(&[&file, &folder, &protected, &missing, &file]),
            &brain,
        );

        assert_eq!(out.findings.len(), 1, "the duplicate entry is dropped");
        assert_eq!(out.findings[0].path, file);
        assert_eq!(out.findings[0].size_bytes, 1_234);
        let rec = &out.recommendations[0];
        assert_eq!(rec.action, Action::Quarantine);
        assert_eq!(rec.risk, RiskBucket::NeedsReview);
        assert!(!rec.reason.is_empty());
        assert_eq!(rec.reason_key.as_deref(), Some("treemap.tagged"));
        assert!(matches!(
            rec.justification,
            Justification::UserTagged { size_bytes: 1_234, .. }
        ));

        let refused: Vec<_> = out.refused.iter().map(|r| r.path.clone()).collect();
        assert_eq!(refused, vec![folder, protected, missing]);
        assert!(out.refused.iter().all(|r| !r.reason.is_empty()));
        assert!(out.refused[0].reason.contains("plain file"));
    }

    /// The snapshot is the map's, not the disk's at send time (review of #105):
    /// a file rewritten between drawing the map and pressing Send is refused,
    /// even when its size did not change.
    #[test]
    fn propose_refuses_a_file_that_changed_since_the_map_read_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let grown = dir.path().join("grown.bin");
        let rewritten = dir.path().join("rewritten.bin");
        fs::write(&grown, b"abc").expect("write");
        fs::write(&rewritten, b"abc").expect("write");
        let tags = tag_all(&[&grown, &rewritten]);

        fs::write(&grown, b"abcdef").expect("grow");
        fs::write(&rewritten, b"xyz").expect("rewrite");
        age_by_an_hour(&rewritten);

        let out = propose(&tags, &Brain::new());
        assert!(out.findings.is_empty(), "{:?}", out.findings);
        assert_eq!(out.refused.len(), 2);
        assert!(out
            .refused
            .iter()
            .all(|r| r.reason.contains("changed after it was tagged")));
    }

    #[test]
    fn tagged_refusal_passes_an_unchanged_file_and_refuses_a_changed_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("a.bin");
        fs::write(&file, b"abc").expect("write");
        let out = propose(&tag_all(&[&file]), &Brain::new());
        let Justification::UserTagged {
            size_bytes,
            modified,
        } = out.recommendations[0].justification.clone()
        else {
            panic!("expected a UserTagged justification");
        };
        assert_eq!(tagged_refusal(&file, size_bytes, modified), None);

        fs::write(&file, b"abcdef").expect("rewrite");
        let reason = tagged_refusal(&file, size_bytes, modified).expect("refused");
        assert!(reason.contains("changed after it was tagged"));

        // Same size, new mtime: still a different file.
        fs::write(&file, b"xyz").expect("same-size rewrite");
        age_by_an_hour(&file);
        let reason = tagged_refusal(&file, size_bytes, modified).expect("refused");
        assert!(reason.contains("changed after it was tagged"));
    }

    #[test]
    fn a_file_on_a_drive_root_is_refused_and_one_level_down_is_not() {
        for root_file in [r"C:\bootmgr", r"\\?\C:\BOOTNXT", r"C:\x\..\bootmgr",
            // `canonicalize` fails here, so the lexical fold must catch it.
            r"C:\winknife-no-such-dir\.\..\bootmgr",
        ] {
            let path = Path::new(root_file);
            let reason = drive_root_refusal(path).expect(root_file);
            assert!(reason.contains("root of a drive"), "{reason}");
            assert!(tagged_refusal(path, 0, None)
                .expect("gate 4 refuses")
                .contains("root of a drive"));
            let out = propose(&[as_tagged(path)], &Brain::new());
            // The global protected check may refuse first, with its own reason.
            assert!(out.findings.is_empty(), "{root_file} must not be proposed");
            assert_eq!(out.refused.len(), 1);
        }
        assert_eq!(drive_root_refusal(Path::new(r"C:\Data\bootmgr")), None);

        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("one-level-down.bin");
        fs::write(&file, b"x").expect("write");
        let out = propose(&tag_all(&[&file]), &Brain::new());
        assert_eq!(out.findings.len(), 1, "{:?}", out.refused);
    }

    #[test]
    fn tagged_refusal_refuses_a_folder_and_a_missing_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(tagged_refusal(dir.path(), 0, None)
            .expect("folder refused")
            .contains("no longer a plain file"));
        assert!(tagged_refusal(&dir.path().join("x"), 0, None).is_some());
    }

    /// `analyze` has no opinions to record, so it must produce none — and in
    /// particular must never produce an actionable recommendation, which since
    /// phase 3 would need a justification it has no way to supply.
    #[test]
    fn the_treemap_proposes_nothing() {
        let brain = crate::core::brain::Brain::new();
        assert!(TreemapModule.analyze(&[], &brain).is_empty());
    }
}
