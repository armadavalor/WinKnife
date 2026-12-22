/**
 * Hand-mirrored counterparts of the serde types in
 * `src-tauri/src/core/types.rs`, `core/module.rs`, `core/events.rs` and
 * `core/error.rs`.
 *
 * When a Rust struct changes, change it here in the same commit
 * (CONVENTIONS.md). The Rust side has wire-format tests pinning the exact JSON
 * these interfaces describe.
 */

import type { Mark } from "$lib/notes";

/* -------------------------------------------------------------------------
 * core/error.rs
 * ---------------------------------------------------------------------- */

/** What every failing command rejects with. */
export interface ApiError {
  /** Stable machine-readable code, e.g. `unknown_module`. */
  code: string;
  /** Human-readable English message, safe to show. */
  message: string;
  /** Extra context; absent rather than null when there is none. */
  detail?: string;
}

/** Narrow an unknown rejection value to an {@link ApiError}. */
export function isApiError(value: unknown): value is ApiError {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.code === "string" && typeof candidate.message === "string"
  );
}

/* -------------------------------------------------------------------------
 * core/types.rs
 * ---------------------------------------------------------------------- */

/** What a {@link Finding} points at. */
export type FindingKind =
  | "file"
  | "directory"
  | "recycleBinItem"
  | "registryEntry"
  | "scheduledTask"
  | "other";

/** Something a module found. Facts only — the opinion is in {@link Recommendation}. */
export interface Finding {
  /** UUID. */
  id: string;
  /** Id of the module that produced it. */
  module: string;
  /** Absolute path (or registry path). */
  path: string;
  kind: FindingKind;
  /** Size in bytes; `0` when the concept does not apply. */
  sizeBytes: number;
  /** RFC 3339 UTC timestamp, or null when the filesystem has none. */
  created: string | null;
  modified: string | null;
  accessed: string | null;
  /** Module-specific extras, e.g. the id of the rule that matched. */
  meta: unknown;
}

/** The three risk buckets: green / yellow / red. */
export type RiskBucket = "safe" | "needsReview" | "doNotDelete";

/**
 * What we propose doing. There is no raw `delete`: removal always means
 * "move to quarantine", which is reversible.
 */
export type ActionKind =
  | "quarantine"
  | "disableStartupEntry"
  | "applyTweak"
  | "ignore"
  | "infoOnly";

/** Where an autostart entry lives, which is also how it gets disabled. */
export type StartupSource =
  | "currentUserRun"
  | "localMachineRun"
  | "localMachineRun32"
  | "userStartupFolder"
  | "commonStartupFolder"
  | "scheduledTask";

/**
 * The machine-checkable half of a recommendation's `reason`.
 *
 * Rust re-derives this at execute time (the executor's fourth gate) and refuses
 * the item when it no longer holds. A mutating action cannot be constructed
 * carrying `informational`, so anything the UI can offer to apply arrives with
 * something the backend will re-check.
 */
export type Justification =
  | { kind: "informational" }
  | { kind: "rule"; packId: string; ruleId: string }
  | {
      kind: "duplicateOf";
      contentHash: string;
      keeper: boolean;
      keeperPath: string | null;
    }
  | { kind: "similarImage"; contentHash: string; keeperPath: string }
  | {
      kind: "startupEntry";
      source: StartupSource;
      key: string;
      command: string;
    }
  | { kind: "tweak"; tweakId: string; observed: number | null }
  | { kind: "userTagged"; sizeBytes: number; modified: string | null };

/** A suggestion about one or more findings. Always carries a `reason`. */
export interface Recommendation {
  id: string;
  findingIds: string[];
  risk: RiskBucket;
  /** 0-100. */
  confidence: number;
  action: ActionKind;
  /** Human-readable justification, shown next to every item. */
  reason: string;
  savingsBytes: number;
  /** What Rust re-verifies before it acts. */
  justification: Justification;
  /** i18n key for `reason`; unknown or missing keys fall back to `reason`. */
  reasonKey?: string;
  /** Values for the `{placeholders}` in the `reasonKey` text. */
  reasonParams?: Record<string, ReasonParam>;
}

/** A placeholder value: literal text, a number, or a nested translated reason. */
export type ReasonParam =
  | string
  | number
  | { key: string; params?: Record<string, ReasonParam> };

/** Outcome of applying one recommendation to one finding. */
export type ExecOutcome =
  | { status: "succeeded" }
  | { status: "skipped"; reason: string }
  | {
      status: "failed";
      error: string;
      /** Windows refused for lack of administrator rights (K-021). */
      needsAdmin?: boolean;
    };

/** How a "Restart as administrator" request ended. */
export type RelaunchOutcome =
  | { status: "started" }
  | { status: "declined" }
  | { status: "failed"; code: number };

/** Per-item result inside an {@link ExecReport}. */
export interface ExecItemResult {
  recommendationId: string;
  findingId: string;
  path: string;
  outcome: ExecOutcome;
  reclaimedBytes: number;
  /** What a move that did happen left undone; absent when nothing was. */
  warnings?: MoveWarning[];
}

/**
 * Something a move that did happen could not do as planned, such as part of a
 * folder staying where it was moved from. Shown under the result.
 */
export interface MoveWarning {
  path: string;
  /** Plain-English reason, written by Rust. */
  reason: string;
}

/* -------------------------------------------------------------------------
 * modules/dns.rs
 * ---------------------------------------------------------------------- */

export type DnsPreset = "cloudflare" | "google" | "quad9" | "automatic";

/** One network adapter that is up (`dns_state`). */
export interface DnsAdapter {
  index: number;
  name: string;
  servers: string[];
  /** True when the servers come from DHCP. */
  automatic: boolean;
}

/** What an adapter had before a change; enough to undo it. */
export interface DnsChange {
  index: number;
  name: string;
  previous: string[];
  previousAutomatic: boolean;
}

export interface DnsState {
  adapters: DnsAdapter[];
  history: DnsChange[];
  elevated: boolean;
}

/** What an execute run actually did. */
export interface ExecReport {
  /** Quarantine batch the moved items landed in, or null. */
  batchId: string | null;
  items: ExecItemResult[];
  reclaimedBytes: number;
}

/* -------------------------------------------------------------------------
 * core/module.rs
 * ---------------------------------------------------------------------- */

/** What a module supports, so the UI can hide what does not apply. */
export interface ModuleCapabilities {
  hasScan: boolean;
  hasExecute: boolean;
  hasSettings: boolean;
}

/** The sidebar tab a tool is listed under (`core::module::ModuleCategory`). */
export type ModuleCategory =
  | "cleanup"
  | "files"
  | "system"
  | "apps"
  | "network"
  | "power"
  | "other";

/** Everything the UI needs to render a module without knowing anything else. */
export interface ModuleManifest {
  /** kebab-case; also the route segment (`/dummy`). */
  id: string;
  /** English display name; the i18n dictionary may override it. */
  name: string;
  description: string;
  /** Icon name the UI maps to an inline SVG. */
  icon: string;
  category: ModuleCategory;
  capabilities: ModuleCapabilities;
}

/* -------------------------------------------------------------------------
 * core/events.rs
 * ---------------------------------------------------------------------- */

/** Payload of `scan:progress`. */
export interface ScanProgress {
  scanId: string;
  module: string;
  itemsScanned: number;
  currentPath: string | null;
  /** 0-100 when it can be estimated at all. */
  pct: number | null;
  /** Items to get through when the total is known (the cleaner's analyse phase). */
  itemsTotal: number | null;
  /** Bytes counted so far, for walks that size what they see (the disk map). */
  bytesScanned?: number | null;
}

/** Payload of `scan:done`. */
export interface ScanDone {
  scanId: string;
  module: string;
  findingCount: number;
}

/** Payload of `exec:progress`. */
export interface ExecProgress {
  scanId: string;
  module: string;
  itemsDone: number;
  itemsTotal: number;
  currentPath: string | null;
}

/** Payload of `quarantine:restore-progress`. */
export interface RestoreProgress {
  batchId: string;
  itemsDone: number;
  itemsTotal: number;
  currentPath: string | null;
}

/** Payload of `quarantine:changed`. */
export interface QuarantineChanged {
  batchId: string | null;
  itemCount: number;
  totalBytes: number;
}

/** Payload of `shutdown:tick`. */
export interface ShutdownTick {
  remainingSecs: number;
}

/* -------------------------------------------------------------------------
 * core/state.rs
 * ---------------------------------------------------------------------- */

/** Everything one scan produced. */
export interface ScanResult {
  scanId: string;
  module: string;
  findings: Finding[];
  recommendations: Recommendation[];
  /** Rules that could not run, as `pack/rule: %VARIABLE%`. */
  skippedRules: string[];
  /** Whether the scan was stopped early, so the lists are incomplete. */
  cancelled: boolean;
}

/* -------------------------------------------------------------------------
 * modules/cleaner.rs
 * ---------------------------------------------------------------------- */

/** Metadata every cleaner finding carries, so the UI can group by pack. */
export interface FindingMeta {
  packId: string;
  packName: string;
  ruleId: string;
  /** Recycle-bin findings only. */
  itemCount?: number;
}

/** Totals for the header line after a scan. */
export interface CleanerSummary {
  safeBytes: number;
  reviewBytes: number;
  blockedItems: number;
}

/** Narrow a duplicate finding's `meta` to {@link DuplicateFindingMeta}. */
export function duplicateMeta(meta: unknown): DuplicateFindingMeta | null {
  if (typeof meta !== "object" || meta === null) {
    return null;
  }
  const candidate = meta as Record<string, unknown>;
  if (
    typeof candidate.setId !== "string" ||
    typeof candidate.contentHash !== "string" ||
    typeof candidate.keeper !== "boolean"
  ) {
    return null;
  }
  return {
    setId: candidate.setId,
    contentHash: candidate.contentHash,
    keeper: candidate.keeper,
    copiesInSet:
      typeof candidate.copiesInSet === "number"
        ? candidate.copiesInSet
        : undefined,
    keeperPath:
      typeof candidate.keeperPath === "string" ? candidate.keeperPath : undefined,
  };
}

/** Narrow a finding's `meta` to {@link FindingMeta}. */
export function findingMeta(meta: unknown): FindingMeta | null {
  if (typeof meta !== "object" || meta === null) {
    return null;
  }
  const candidate = meta as Record<string, unknown>;
  if (
    typeof candidate.packId !== "string" ||
    typeof candidate.packName !== "string" ||
    typeof candidate.ruleId !== "string"
  ) {
    return null;
  }
  return {
    packId: candidate.packId,
    packName: candidate.packName,
    ruleId: candidate.ruleId,
    itemCount:
      typeof candidate.itemCount === "number" ? candidate.itemCount : undefined,
  };
}

/* -------------------------------------------------------------------------
 * modules/duplicates.rs
 * ---------------------------------------------------------------------- */

/** One copy inside a {@link DuplicateSet}. */
export interface DuplicateCopy {
  findingId: string;
  path: string;
  /** RFC 3339 UTC, or null. */
  created: string | null;
  modified: string | null;
  /** Whether the heuristic suggests keeping this one. */
  keeper: boolean;
  keeperScore: number;
  keeperReason: string;
}

/** A set of files with identical content. */
export interface DuplicateSet {
  id: string;
  /** Hex blake3 of the content. */
  contentHash: string;
  /** Size of one copy. */
  sizeBytes: number;
  /** Every copy, keeper first. */
  copies: DuplicateCopy[];
  /** `sizeBytes * (copies - 1)`. */
  wastedBytes: number;
}

/** A name excluded because it is a second name for a file already in the set. */
export interface LinkedName {
  path: string;
  sameFileAs: string;
  note: string;
}

/** What one duplicate scan produced. */
export interface DuplicateScan {
  findings: Finding[];
  sets: DuplicateSet[];
  linkedNames: LinkedName[];
  skippedRoots: string[];
  filesHashed: number;
  /** Candidates that could not be read and were left out. */
  unreadable: number;
  cancelled: boolean;
}

/** What `start_duplicate_scan` hands back. */
export interface DuplicateScanResult {
  scanId: string;
  scan: DuplicateScan;
  /** One per copy. Never `safe`. */
  recommendations: Recommendation[];
  wastedBytes: number;
  /** Folders whose whole file set is equal, largest waste first. */
  folderGroups: FolderGroup[];
}

/** Which folder of a group stays. Mirrors `folders::KeepRule`. */
export type KeepRule =
  | { kind: "oldest" }
  | { kind: "newest" }
  | { kind: "preferredFolder"; folder: string };

/** One folder in a duplicate-folder group. */
export interface FolderMember {
  path: string;
  created: string | null;
  modified: string | null;
  keeper: boolean;
  /** Under a protected path: never selectable. */
  protected: boolean;
  reason: string;
  findingIds: string[];
  recommendationIds: string[];
}

/** Folders with equal file sets. */
export interface FolderGroup {
  /** Content-based; stable across scans, used by "Ignore this group". */
  id: string;
  sizeBytes: number;
  fileCount: number;
  wastedBytes: number;
  keepRule: KeepRule;
  /** Keeper first. */
  members: FolderMember[];
}

/** What `set_folder_keep_rule` hands back. */
export interface FolderGroupUpdate {
  group: FolderGroup;
  /** Recommendation ids the group had before; gone now. */
  replaced: string[];
  recommendations: Recommendation[];
}

/** One image in a look-alike group (research C18). */
export interface ImageMember {
  path: string;
  width: number;
  height: number;
  sizeBytes: number;
  keeper: boolean;
  /** Under a protected path: never selectable. */
  protected: boolean;
  /** 0–100, against the keeper. */
  similarity: number;
  reason: string;
  findingIds: string[];
  recommendationIds: string[];
}

/** Images that look alike (not byte-equal). */
export interface ImageGroup {
  id: string;
  /** Keeper first. */
  members: ImageMember[];
}

/** What `start_similar_image_scan` hands back. */
export interface SimilarImageScanResult {
  scanId: string;
  groups: ImageGroup[];
  /** One per image. Never `safe`; keepers never move. */
  recommendations: Recommendation[];
  skippedRoots: string[];
  unreadable: number;
  /** Online-only cloud images, skipped unopened so nothing was downloaded. */
  cloudOnly: number;
  cancelled: boolean;
}

/** What `set_similar_image_keeper` hands back. */
export interface ImageGroupUpdate {
  group: ImageGroup;
  replaced: string[];
  recommendations: Recommendation[];
}

/** Metadata every duplicate finding carries. */
export interface DuplicateFindingMeta {
  setId: string;
  contentHash: string;
  keeper: boolean;
  /** How many copies the set holds, including the keeper. */
  copiesInSet?: number;
  /**
   * The copy this one was declared identical to.
   *
   * The executor re-reads it at execute time: if the keeper is gone by then,
   * quarantining this copy would leave the user with none, so it is skipped and
   * reported instead.
   */
  keeperPath?: string;
}

/** Extension classes the duplicates route filters by. */
export type ExtensionClass = "all" | "images" | "video" | "documents" | "other";

/* -------------------------------------------------------------------------
 * core/platform/volume.rs
 * ---------------------------------------------------------------------- */

/** What kind of volume a drive letter is. */
export type DriveKind =
  | "fixed"
  | "removable"
  | "network"
  | "optical"
  | "other";

/** One drive, as the treemap's selector shows it. */
export interface DriveInfo {
  /** Root path, e.g. `C:\`. */
  root: string;
  label: string | null;
  totalBytes: number;
  freeBytes: number;
  kind: DriveKind;
}

/* -------------------------------------------------------------------------
 * modules/treemap.rs
 * ---------------------------------------------------------------------- */

/** Colour class of a rectangle. */
export type TreemapCategory =
  | "directory"
  | "video"
  | "image"
  | "audio"
  | "archive"
  | "code"
  | "system"
  | "other";

/** Bytes of one category below a folder. */
export interface CategorySize {
  category: TreemapCategory;
  bytes: number;
}

/** One rectangle to draw. */
export interface TreeChild {
  /** Absolute path; empty for the folded "everything else" row. */
  path: string;
  name: string;
  /** For a directory this is its aggregated total. */
  sizeBytes: number;
  /**
   * Whether `sizeBytes` is the whole truth.
   *
   * `false` means something below could not be read, or the scan never covered
   * it — either way the number is a floor and must not be drawn as a fact.
   */
  sized: boolean;
  isDir: boolean;
  /** A reparse point: drawn so it is visible, never counted. */
  isLink: boolean;
  category: TreemapCategory;
  /** `1`, except for the folded tail row. */
  itemCount: number;
  /** A plain file's mtime when the map read it; `null` for anything else. */
  modified: string | null;
  /** Files it stands for: everything below a folder, `1` for a file. */
  fileCount: number;
  /** A folder's biggest category by bytes; `null` for files or when unknown. */
  dominant: TreemapCategory | null;
}

/** A path the disk map's tag list could not take, with Rust's reason. */
export interface TaggedRefusal {
  path: string;
  reason: string;
  reasonKey?: string;
  reasonParams?: Record<string, ReasonParam>;
}

/** The tag list turned into a stored scan `execute` can act on (C13). */
export interface TaggedProposal {
  scanId: string;
  findings: Finding[];
  recommendations: Recommendation[];
  /** Tagged paths Rust would not accept: protected, folders, missing. */
  refused: TaggedRefusal[];
}

/** One directory's worth of rectangles. */
export interface TreeLevel {
  path: string;
  totalBytes: number;
  sized: boolean;
  /** Whether this directory could be listed just now. */
  readable: boolean;
  children: TreeChild[];
  /** How many rows the tail stands for. */
  folded: number;
  unreadableBelow: number;
  compressedBelow: number;
  /** Files below this folder, at every depth. */
  fileCount: number;
  /** Bytes per category below this folder, largest first, empty ones left out. */
  categoryBytes: CategorySize[];
  /** Root first, this directory last. */
  breadcrumb: string[];
}

/** The header of a cached per-drive scan. */
export interface CachedScan {
  root: string;
  /** RFC 3339 UTC. */
  scannedAt: string;
  totalBytes: number;
  fileCount: number;
  dirCount: number;
  unreadableDirs: number;
  /** False when the walk was stopped early. */
  complete: boolean;
}

/** What `treemap_scan` hands back. */
export interface TreemapScanResult {
  scanId: string;
  summary: CachedScan;
  /** Reparse points drawn but deliberately not counted. */
  links: string[];
  unreadable: string[];
  cancelled: boolean;
  level: TreeLevel;
}

/* -------------------------------------------------------------------------
 * modules/startup.rs
 * ---------------------------------------------------------------------- */

/** What the known-app list advises. Never acts on its own. */
export type StartupVerdict =
  | "keep"
  | "user-choice"
  | "safe-to-disable"
  | "unknown";

/** Estimated effect on logon time. Always presented as an estimate. */
export type StartupImpact = "low" | "medium" | "high";

/** One thing that runs at logon. */
export interface StartupEntry {
  /** `{source}:{key}`. */
  id: string;
  name: string;
  source: StartupSource;
  /** Value name, shortcut file name or task path. */
  key: string;
  /** Human-readable location, e.g. `HKCU\…\Run`. */
  location: string;
  command: string;
  target: string | null;
  enabled: boolean;
  /** Windows owns it: the toggle is disabled and `osReason` says why. */
  osOwned: boolean;
  osReason: string | null;
  publisher: string | null;
  signed: boolean;
  signatureNote: string;
  impact: StartupImpact;
  /** How the estimate was arrived at, in words. */
  impactReason: string;
  verdict: StartupVerdict;
  category: string | null;
  note: string;
  /**
   * Set when WinKnife holds this shortcut as off while one by the same name is
   * still in the Startup folder, so it still runs at logon (issue #21). The
   * path of that shortcut.
   */
  leftoverShortcut?: string | null;
}

/** What one enumeration produced. */
export interface StartupScan {
  entries: StartupEntry[];
  /** Sources that could not be read, so a partial list says so. */
  unreadable: string[];
}

/** What `startup_scan` hands back. */
export interface StartupScanResult {
  scanId: string;
  scan: StartupScan;
  /** One per toggleable entry; a disable applies one of these. */
  recommendations: Recommendation[];
}

/* -------------------------------------------------------------------------
 * modules/tweaks.rs
 * ---------------------------------------------------------------------- */

/** What it takes for a tweak to show. */
export type TweakRestart = "none" | "explorer" | "reboot";

/** How far an applied tweak can be taken back. */
export type TweakUndoability = "reversible" | "reversibleAfterRestart" | "notUndoable";

/** Page section a tweak belongs to. */
export type TweakCategory = "explorer" | "taskbarStart" | "privacy" | "input" | "appearance";

/** One catalogue tweak with its live value. */
export interface TweakState {
  id: string;
  /** Plain-language name. */
  name: string;
  reason: string;
  category: TweakCategory;
  /** Which Windows versions it does anything on. */
  appliesTo: string;
  /** Exact registry path, value name included. */
  path: string;
  /** The value now; `null` when it is not set. */
  current: number | null;
  /** The value applying writes. */
  target: number;
  /** WinKnife set it and it still holds what WinKnife wrote: undo is available. */
  applied: boolean;
  restart: TweakRestart;
  undoability: TweakUndoability;
  /** Where the value's meaning is documented. */
  sourceUrl: string;
  /** Why it could not be read or judged; such a row gets no action. */
  error: string | null;
  /** WinKnife set it, but the live value has changed since: why, in words. */
  drift: string | null;
}

/** One value that stops or holds back Windows Update. Read-only report. */
export interface UpdateBlock {
  path: string;
  value: string;
  reason: string;
}

/** What `tweaks_update_status` found; `errors` lists values it could not read. */
export interface UpdateStatus {
  blocks: UpdateBlock[];
  errors: string[];
}

/** What `tweaks_scan` hands back. */
export interface TweaksScanResult {
  scanId: string;
  tweaks: TweakState[];
  /** One per tweak that can still be applied; applying runs one of these. */
  recommendations: Recommendation[];
}

/* -------------------------------------------------------------------------
 * modules/context_menu.rs
 * ---------------------------------------------------------------------- */

/** One right-click menu entry and who owns it. */
export interface ContextMenuEntry {
  id: string;
  /** A `shell` verb, or a `shellex` COM handler. */
  kind: "verb" | "handler";
  /** `HKCU` or `HKLM`. */
  hive: string;
  /** Class key the entry hangs off, e.g. `Directory\Background`. */
  scope: string;
  name: string;
  label: string | null;
  /** The verb's command line, or the handler's CLSID. */
  target: string | null;
  /** Registry key the entry lives under. */
  path: string;
  file: string | null;
  /** Signer of `file`; `null` means the owner is unknown. */
  publisher: string | null;
  disabled: boolean;
  /** `false` for machine-wide entries, which are never written. */
  editable: boolean;
  /** WinKnife disabled it and can put it back. */
  undoable: boolean;
  reason: string;
  reasonKey?: string;
  reasonParams?: Record<string, ReasonParam>;
}

/** What `context_menu_scan` hands back. */
export interface ContextMenuScanResult {
  scanId: string;
  entries: ContextMenuEntry[];
  /** One per entry that can still be disabled. */
  recommendations: Recommendation[];
}

/* -------------------------------------------------------------------------
 * commands.rs — settings
 * ---------------------------------------------------------------------- */

/** One rule pack as the settings page sees it. */
export interface PackView {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
  enabledByDefault: boolean;
  ruleCount: number;
}

/** The cleaner's settings plus the packs that loaded. */
export interface CleanerSettingsView {
  packs: PackView[];
}

/** Duplicate-finder settings. */
export interface DuplicatesSettings {
  minSizeBytes: number;
  roots: string[];
}

/** Quarantine retention, already validated by Rust. */
export interface QuarantineSettings {
  retentionDays: number;
  maxBytes: number;
}

/** Everything the settings page reads and writes. */
export interface AppSettings {
  cleaner: CleanerSettingsView;
  duplicates: DuplicatesSettings;
  quarantine: QuarantineSettings;
}

/**
 * A checked profile, nothing applied yet. `recommendations` apply its tweaks
 * through `execute`; `settings` is what saving would store.
 */
export interface ProfilePreview {
  scanId: string;
  tweaks: TweakState[];
  recommendations: Recommendation[];
  settings: AppSettings;
}

/* -------------------------------------------------------------------------
 * core/history.rs and the dashboard
 * ---------------------------------------------------------------------- */

/** One line of a module's history. Facts about a past run, nothing actionable. */
export interface ScanRecord {
  module: string;
  /** RFC 3339 UTC. */
  startedAt: string;
  finishedAt: string | null;
  findingCount: number;
  /** An estimate from that run, and shown as one. */
  reclaimableBytes: number;
  /** `done` or `cancelled`. */
  status: string;
}

/** One module's dashboard card. */
export interface ModuleCard {
  module: string;
  /** Null when it has never been run on this machine. */
  lastScan: ScanRecord | null;
}

/** Everything the dashboard shows, in one round trip. */
export interface DashboardSummary {
  modules: ModuleCard[];
  quarantine: QuarantineStats;
  timer: TimerStatus;
  drives: DriveInfo[];
}

/* -------------------------------------------------------------------------
 * core/quarantine.rs
 * ---------------------------------------------------------------------- */

/** One row of the quarantine ledger. */
export interface QuarantineItem {
  id: string;
  batchId: string;
  originalPath: string;
  quarantinePath: string;
  sizeBytes: number;
  /** RFC 3339 UTC. */
  quarantinedAt: string;
  purgeAfter: string;
  restoredAt: string | null;
  /**
   * When a restore was refused because the item is encrypted. Such an item
   * is kept until the user removes it (decision b, 2026-10-12). Absent from
   * older backends.
   */
  restoreRefusedAt?: string | null;
}

/** A batch as the drawer shows it. */
export interface QuarantineBatch {
  batchId: string;
  itemCount: number;
  sizeBytes: number;
  quarantinedAt: string;
  purgeAfter: string;
}

/** Totals across everything still held. */
export interface QuarantineStats {
  itemCount: number;
  totalBytes: number;
  /** Ledger rows that no longer parse and are therefore not counted above. */
  unreadableRows: number;
  /**
   * Items whose encrypted restore was refused, which only the user removes
   * (round 4).
   */
  refusedItems?: number;
  /**
   * Bytes held by those items. They are not counted against the size cap and
   * are never evicted for it (round 4).
   */
  refusedBytes?: number;
  /** The size cap in force, on the other items' bytes only (round 3). */
  capBytes?: number;
}

/** What restoring one item did. */
export interface RestoreOutcome {
  itemId: string;
  restoredTo: string;
  /** True when the original path was occupied and a suffix was added. */
  renamed: boolean;
  /** What the restore's move left undone; absent when nothing was. */
  warnings?: MoveWarning[];
}

/** One item that could not be restored. */
export interface RestoreFailure {
  itemId: string;
  error: string;
}

/** What restoring a batch did. */
export interface RestoreReport {
  restored: RestoreOutcome[];
  failed: RestoreFailure[];
  /** The user pressed Stop; the rest of the batch is still in quarantine. */
  cancelled: boolean;
}

/** What a purge removed. */
export interface PurgeReport {
  purgedItems: number;
  freedBytes: number;
  /** Ids whose files could not be removed; the next purge retries them. */
  failedItems: string[];
  /**
   * Batches this purge took items out of. The size cap evicts oldest-first
   * across batch boundaries, so a batch can lose part of itself.
   */
  affectedBatches: string[];
  /** Why each failed id could not be removed. */
  failureReasons: Record<string, PurgeFailure>;
}

/** Why a purge could not remove one item. */
export type PurgeFailure = "locked" | "accessDenied" | "outsideQuarantine" | "other";

/* -------------------------------------------------------------------------
 * modules/shutdown_timer.rs
 * ---------------------------------------------------------------------- */

/* modules/keep_awake.rs */

/** Whether the machine is being kept awake, and until when. */
export interface KeepAwakeStatus {
  active: boolean;
  /** Wall-clock end of the session (RFC 3339), or null when idle. */
  deadline: string | null;
  /** Whether the screen is kept on as well. */
  display: boolean;
}

/** Where a note sits among other windows. */
export type NoteLayer = "normal" | "top" | "desktop";

/** The part of a sticky note its own window edits. Times are Unix milliseconds. */
export interface NoteContent {
  text: string;
  /** Formatting; positions count UTF-16 units, as JavaScript does. */
  marks: Mark[];
  paper: "straw" | "shell" | "sage" | "sky" | "lilac" | "ink";
  layer: NoteLayer;
  /** Rolled up to its title. */
  folded: boolean;
  remindAt: number | null;
  /** The reminder went off and nobody has answered it yet. */
  due: boolean;
  /** Shown only while this app is in front. */
  app: string | null;
}

/** How a note looks; see `Style` in `modules/notes.rs`. */
export interface NoteStyle {
  /** Empty for the default font. */
  font: string;
  fontSize: number;
  /** Percent of the font size. */
  lineSpacing: number;
  /** Of the background, in percent. */
  opacity: number;
  /** `#rrggbb` instead of the paper's colour. */
  color: string | null;
  /** `#rrggbb`, or null for a colour that suits the background. */
  ink: string | null;
}

export interface Note extends NoteContent {
  id: string;
  style: NoteStyle;
  /** When the background picture was set. */
  image: number | null;
  /** Unscaled width and height. */
  size: [number, number] | null;
  open: boolean;
  trashedAt: number | null;
  updatedAt: number;
}

/** The four choices of the Windows + P menu. */
export type DisplayTopology = "internal" | "clone" | "extend" | "external";

/** A connected screen; `placement` is null while it is off. */
export interface DisplayRow {
  id: string;
  name: string | null;
  internal: boolean;
  placement: { x: number; y: number; width: number; height: number; refresh: [number, number] } | null;
}

export interface DisplaysView {
  displays: DisplayRow[];
  topology: DisplayTopology | null;
  presets: { id: string; name: string; available: boolean; current: boolean }[];
  canUndo: boolean;
}

export type DisplayChange =
  | { kind: "topology"; topology: DisplayTopology }
  | { kind: "display"; id: string; on: boolean }
  | { kind: "preset"; id: string }
  | { kind: "undo" };

/** A connected display. A null percentage means hardware control is unavailable. */
export interface MonitorBrightnessRow {
  id: string;
  name: string;
  number: number;
  internal: boolean;
  connectionKnown: boolean;
  ddcResponded: boolean;
  percent: number | null;
  contrastPercent: number | null;
  brightnessRange: MonitorControlRange | null;
  contrastRange: MonitorControlRange | null;
}

export interface MonitorControlRange {
  min: number;
  current: number;
  max: number;
}

export interface MonitorCapabilities {
  mccsVersion: string | null;
  vcpCodes: string[];
}

export interface BrightnessProfile {
  id: string;
  name: string;
  displays: Record<string, { brightness: number | null; contrast: number | null }>;
}

export interface BrightnessProfiles {
  profiles: BrightnessProfile[];
  canUndo: boolean;
}

export interface BrightnessBatch {
  applied: number;
  skipped: number;
  failed: number;
  canUndo: boolean;
}

/** What happens when a timer reaches zero. */
export type PowerAction = "shutdown" | "restart" | "sleep";

/** How the user expressed the target. */
export type ScheduleMode =
  | { mode: "in"; minutes: number }
  | { mode: "at"; hour: number; minute: number };

/** The armed timer. */
export interface ActiveTimerView {
  id: string;
  action: PowerAction;
  /** RFC 3339 UTC. */
  target: string;
  scheduledAt: string;
  remainingSecs: number;
}

/** Current timer state. */
export interface TimerStatus {
  active: ActiveTimerView | null;
  /** True when this build logs power actions instead of performing them. */
  dryRun: boolean;
}

/** System Protection as far as WinKnife can read it, without changing it. */
export type Protection = "on" | "off" | "unknown";

/** `restore_point_status`: read-only, never touches System Protection. */
export interface RestorePointStatus {
  protection: Protection;
  /** Why the status is what it is, in words. */
  reason: string;
  reasonKey?: string;
  defaultDescription: string;
  maxDescriptionChars: number;
}

/** What one `restore_point_create` came to. Each maps to one sentence. */
export type CreateOutcome =
  | { state: "created" }
  | { state: "skipped" }
  | { state: "maybeSkipped" }
  | { state: "protectionOff" }
  | { state: "declined" }
  | { state: "timedOut" }
  | { state: "failed"; code: number };

/* -------------------------------------------------------------------------
 * modules/hosts.rs
 * ---------------------------------------------------------------------- */

/** What one hosts line is. `comment.disabled`: a commented-out entry. */
export type HostsLineKind =
  | { kind: "blank" }
  | { kind: "comment"; disabled: boolean }
  | { kind: "entry"; ip: string; hostnames: string[]; comment: string | null }
  | { kind: "invalid"; reason: string; reasonKey?: string; reasonParams?: Record<string, ReasonParam> };

/** One parsed line; `number` is 1-based. */
export interface HostsLine {
  number: number;
  text: string;
  kind: HostsLineKind;
}

/** `hosts_read`: the file as it is on disk. */
export interface HostsDocument {
  path: string;
  /** False: there is no hosts file; saving creates one. */
  exists: boolean;
  /** `
` line ends. */
  text: string;
  encoding: string;
  lineEnding: string;
  /** Set when the file can be viewed but not edited here. */
  readOnly: string | null;
  lines: HostsLine[];
  /** The exact command behind the "Flush DNS cache" button. */
  flushDnsCommand: string;
}

/** A reason the text cannot be saved. */
export interface HostsProblem {
  line: number | null;
  reason: string;
  reasonKey?: string;
  reasonParams?: Record<string, ReasonParam>;
}

/** One diff row; `gap` stands for unchanged lines left out. */
export type HostsDiffLine =
  | { op: "same"; text: string }
  | { op: "added"; text: string }
  | { op: "removed"; text: string }
  | { op: "gap"; lines: number };

/** `hosts_preview`: validation and diff. Writes nothing. */
export interface HostsPreview {
  problems: HostsProblem[];
  diff: HostsDiffLine[];
  changed: boolean;
}

/** What one save or restore came to. Each maps to one sentence. */
export type HostsSaveOutcome = (
  | { state: "written" }
  | { state: "noChange" }
  | { state: "declined" }
  | { state: "changed" }
  | { state: "invalid" }
  | { state: "verifyFailed" }
  | { state: "timedOut" }
  | { state: "failed"; code: number }
) & {
  /** The backup taken before the write, when one was. */
  backup: string | null;
};

/** One backup in app data. */
export interface HostsBackup {
  name: string;
  size: number;
  takenAt: string;
}

/* -------------------------------------------------------------------------
 * modules/repair.rs (C6)
 * ---------------------------------------------------------------------- */

export type RepairTool =
  | "sfc"
  | "check-health"
  | "scan-health"
  | "restore-health"
  | "analyze-component-store"
  | "flush-dns"
  | "winsock-reset"
  | "reset-windows-update";

export type RepairVerdict =
  | "no-problems"
  | "done"
  | "repaired"
  | "could-not-repair"
  | "restart-needed"
  | "store-repairable"
  | "cleanup-recommended"
  | "cleanup-not-needed"
  | "failed"
  | "cancelled"
  | "unknown";

export interface RepairToolInfo {
  tool: RepairTool;
  /** The exact command line run. */
  command: string;
  needsConfirm: boolean;
  /** True only when the tool downloads through Windows Update (DISM RestoreHealth). */
  usesWindowsUpdate: boolean;
}

export interface RepairOutcome {
  tool: RepairTool;
  command: string;
  verdict: RepairVerdict;
  exitCode: number | null;
  /** The saved full log; null if it could not be written. */
  logPath: string | null;
}

/** Payload of `repair:output`. A progress line is replaced by the next line. */
export interface RepairLine {
  tool: RepairTool;
  text: string;
  progress: boolean;
}

/* -------------------------------------------------------------------------
 * modules/legacy_panels.rs
 * ---------------------------------------------------------------------- */

/** Section a legacy panel sits in. */
export type PanelGroup = "system" | "hardware" | "network" | "apps" | "diagnostics";

/** One `legacy_panels_list` entry. The UI sends back only the id. */
export interface PanelInfo {
  id: string;
  group: PanelGroup;
  name: string;
  description: string;
  /** False when the window is not on this edition of Windows. */
  available: boolean;
}
/* -------------------------------------------------------------------------
 * modules/empty_folders.rs
 * ---------------------------------------------------------------------- */

/** Metadata an empty-folder finding carries. */
export interface EmptyFolderMeta {
  /** How many empty folders are nested inside this one. */
  nested: number;
  /** True for a folder Windows marks as a system folder. */
  system: boolean;
}

/** What `start_empty_folder_scan` hands back. */
export interface EmptyFolderScanResult {
  scanId: string;
  root: string;
  /** The topmost empty folders. */
  findings: Finding[];
  recommendations: Recommendation[];
  unreadable: number;
  skippedProtected: number;
  foldersVisited: number;
  cancelled: boolean;
}

/** `finding.meta` of an uninstaller-leftover finding. */
export interface LeftoverMeta {
  /** Files inside the folder (a lower bound when `incomplete`). */
  files: number;
  /** The folder holds a link or junction, so it cannot be moved. */
  hasReparse: boolean;
  /** Part of the folder could not be read. */
  incomplete: boolean;
}

export interface LeftoverScanResult {
  scanId: string;
  roots: string[];
  /** Folders no installed app claims. */
  findings: Finding[];
  recommendations: Recommendation[];
  unreadable: number;
  installedApps: number;
  cancelled: boolean;
}

/* -------------------------------------------------------------------------
 * modules/archiver.rs
 * ---------------------------------------------------------------------- */

/** `Finding.meta` of a big-file archiver finding. */
export interface ArchiverMeta {
  root: string;
  ageDays: number;
}

/** What `start_archiver_scan` returns. */
export interface ArchiverScanResult {
  scanId: string;
  root: string;
  /** Large files unused for a long time. */
  findings: Finding[];
  recommendations: Recommendation[];
  unreadable: number;
  skippedProtected: number;
  entriesSeen: number;
  cancelled: boolean;
  minSizeBytes: number;
  minAgeDays: number;
}

/** One line of the manifest written next to the archived files. */
export interface ArchiveManifestEntry {
  archivedAt: string;
  originalPath: string;
  archivedPath: string;
  sizeBytes: number;
  hash: string;
  quarantineItemId: string;
  batchId: string;
}

/** How one file of an archive run fared. */
export type ArchiveOutcome =
  | { outcome: "archived"; entry: ArchiveManifestEntry; manifestWarning: string | null }
  | { outcome: "refused"; reason: string }
  | { outcome: "copyFailed"; reason: string }
  | { outcome: "cancelled" }
  | { outcome: "quarantineFailed"; archivedPath: string; reason: string };

/** One file of an archive run. */
export type ArchiveItemReport = { findingId: string; path: string } & ArchiveOutcome;

/** What `archive_files` returns. */
export interface ArchiveReport {
  destination: string;
  manifestPath: string;
  batchId: string;
  items: ArchiveItemReport[];
  cancelled: boolean;
}

/* -------------------------------------------------------------------------
 * modules/file_unlocker.rs
 * ---------------------------------------------------------------------- */

/** What kind of program holds a file, as the Restart Manager reports it. */
export type AppKind =
  | "window_app"
  | "console"
  | "service"
  | "explorer"
  | "critical"
  | "unknown";

/** One program holding one or more of the picked files. */
export interface LockRow {
  pid: number;
  /** Process start time as decimal text (too large for a JS number). */
  start_time: string;
  app_name: string;
  exe_path: string | null;
  kind: AppKind;
  service_name: string | null;
  /** Whether "Ask to close" may be offered (window and console apps only). */
  can_close: boolean;
  /** Stable reason code: window, console, service, explorer, critical, unknown, system, self. */
  reason_code: string;
  /** Human-readable reason, English, built in Rust. */
  reason: string;
  reasonKey?: string;
  reasonParams?: Record<string, ReasonParam>;
  /** The first few held files (only when attributed). */
  held_files: string[];
  held_count: number;
  /** False when too many files were queried to say which ones a program holds. */
  attributed: boolean;
}

/** A picked path that was not checked. */
export interface SkippedPath {
  path: string;
  reason: string;
  reasonKey?: string;
}

/** Result of `unlocker_query`. */
export interface UnlockerReport {
  rows: LockRow[];
  files_checked: number;
  /** A folder had more files than `cap`; only the first `cap` were checked. */
  capped: boolean;
  cap: number;
  skipped: SkippedPath[];
  unreadable: number;
}

/** What happened after asking a program to close. */
export type CloseOutcome =
  | { status: "closed" }
  | { status: "still_running" }
  | { status: "already_exited" }
  | { status: "refused"; reason: string };

/** Result of `unlocker_request_close`. */
export interface CloseReport {
  outcome: CloseOutcome;
  exe_path: string | null;
}

/* modules/apps.rs */

export type AppSource = "win32" | "store";
export type PackageKind = "app" | "framework" | "resource";

/** One installed program or Store package. Read-only. */
export interface AppEntry {
  id: string;
  source: AppSource;
  name: string;
  publisher: string | null;
  version: string | null;
  installDate: string | null;
  sizeKb: number | null;
  installFolder: string | null;
  family: string | null;
  kind: PackageKind;
  canCheckSigner: boolean;
}

export interface AppsList {
  entries: AppEntry[];
  notes: string[];
}

export interface SignerInfo {
  state: "signed" | "unsigned" | "unknown";
  publisher: string | null;
}

/* -------------------------------------------------------------------------
 * modules/network.rs
 * ---------------------------------------------------------------------- */

/** Where a socket can be reached from. */
export type NetworkReach = "allInterfaces" | "localOnly" | "oneInterface";

/** One line on the Network page (`network_list`). */
export interface PortRow {
  protocol: "TCP" | "UDP";
  kind: "listening" | "connection";
  /** `LISTEN`, `ESTABLISHED`; null for UDP. */
  state: string | null;
  localAddress: string;
  localPort: number;
  remoteAddress: string | null;
  remotePort: number | null;
  reach: NetworkReach;
  pid: number;
  processName: string;
  exePath: string | null;
  reason: string;
  reasonKey?: string;
  reasonParams?: Record<string, ReasonParam>;
}

/* -------------------------------------------------------------------------
 * Environment variables (C15, K-024) — mirrors modules/env_vars.rs
 * ---------------------------------------------------------------------- */

/** `user`: HKCU, editable. `system`: HKLM, always read-only. */
export type EnvScope = "user" | "system";

/** A value and its kind: `expand` true = REG_EXPAND_SZ, false = REG_SZ. */
export interface EnvValue {
  value: string;
  expand: boolean;
}

export type EnvFlagKind = "empty" | "duplicate" | "missing" | "unresolved";

export interface EnvEntryFlag {
  kind: EnvFlagKind;
  reason: string;
  reasonKey?: string;
  reasonParams?: Record<string, ReasonParam>;
}

/** One `;`-separated entry of a list value such as PATH. */
export interface EnvPathEntry {
  text: string;
  /** After `%VAR%` expansion, when it differs from `text`. */
  expanded: string | null;
  flags: EnvEntryFlag[];
}

export interface EnvVar {
  name: string;
  value: string;
  expand: boolean;
  scope: EnvScope;
  editable: boolean;
  readOnlyReason: string | null;
  readOnlyReasonKey?: string;
  isList: boolean;
  entries: EnvPathEntry[];
}

/** A change WinKnife made that `env_vars_undo` can still put back. */
export interface EnvUndoEntry {
  name: string;
  deleted: boolean;
}

/** `env_vars_list`. Read-only. */
export interface EnvListing {
  user: EnvVar[];
  system: EnvVar[];
  undo: EnvUndoEntry[];
}

/** `new: null` deletes; `expected` is what the user was shown (null when adding). */
export interface EnvChange {
  name: string;
  scope: EnvScope;
  new: EnvValue | null;
  expected: EnvValue | null;
}

/** `env_vars_preview`: what would change. Writes nothing. */
export interface EnvPreview {
  before: EnvValue | null;
  after: EnvValue | null;
  diff: HostsDiffLine[];
}

/* -------------------------------------------------------------------------
 * modules/scheduled_scan.rs (C11)
 * ---------------------------------------------------------------------- */

/** How often the scheduled scan runs; `weekday` counts from Monday = 0. */
export type ScheduleFrequency =
  | { kind: "off" }
  | { kind: "daily" }
  | { kind: "weekly"; weekday: number };

/** Saved schedule. `armedAt` is set by the backend; send it back untouched. */
export interface ScheduledScanSettings {
  frequency: ScheduleFrequency;
  hour: number;
  minute: number;
  /** Opt-in, off by default: move only green items to quarantine after a run. */
  autoQuarantine: boolean;
  armedAt?: string | null;
}

export interface BucketTotals {
  count: number;
  bytes: number;
}

export type AutoQuarantineSkip = "busy" | "cancelled" | "failed" | "manualReview";

export type AutoQuarantineOutcome =
  | { kind: "ran"; moved: number; notMoved: number; bytes: number; batchId: string | null }
  | { kind: "skipped"; reason: AutoQuarantineSkip };

/** What a scheduled run left behind. */
export interface ScheduledReport {
  scanId: string;
  ranAt: string;
  cancelled: boolean;
  safe: BucketTotals;
  review: BucketTotals;
  blocked: BucketTotals;
  autoQuarantine: AutoQuarantineOutcome | null;
}

export interface ScheduledScanState {
  settings: ScheduledScanSettings;
  lastReport: ScheduledReport | null;
}

/** A newer release the user has not snoozed or skipped (`core/update_check.rs`). */
export interface UpdateNotice {
  version: string;
  url: string;
}

/** `update:progress` payload; `total` is null when the server sends no length. */
export interface UpdateProgress {
  downloaded: number;
  total: number | null;
}

export interface UpdateState {
  enabled: boolean;
  /** The one-time opt-in question has been answered. */
  prompted: boolean;
  notice: UpdateNotice | null;
}

/** Live wallpaper settings as persisted by the backend. */
export interface WallpaperPreferences {
  enabled: boolean;
  packageId: string;
  fps: 15 | 20 | 30;
  pauseOnBattery: boolean;
}

/** Wallpaper package metadata, without access to its filesystem path. */
export interface WallpaperPackage {
  id: string;
  name: string;
  layout: WallpaperLayout;
}

/** How a wallpaper package covers several monitors. */
export type WallpaperLayout = "virtual-desktop" | "per-monitor";

export interface WallpaperConfiguration {
  preferences: WallpaperPreferences;
  packages: WallpaperPackage[];
}

/** What a wallpaper import reads: a package folder, a video file or a Wallpaper Engine project. */
export type WallpaperSource = "folder" | "video" | "wallpaperEngine";

/** Bytes copied by a running wallpaper import; `total` is null for folders. */
export interface WallpaperImportProgress {
  copied: number;
  total: number | null;
}

/** Wallpaper Engine project type; only video and web can be imported. */
export type WorkshopKind = "video" | "web" | "scene" | "application" | "unknown";

/** A Wallpaper Engine project found in a Steam library. */
export interface WorkshopProject {
  path: string;
  title: string;
  kind: WorkshopKind;
  hasPreview: boolean;
  /** It declares settings Wallpaper Engine would pass in; WinKnife shows the defaults. */
  usesProperties: boolean;
}

export type TaskbarMode = "normal" | "clear" | "opaque" | "blur" | "acrylic";

export interface TaskbarSettings {
  enabled: boolean;
  mode: TaskbarMode;
  rgba: [number, number, number, number];
  maximizedMode: TaskbarMode | null;
}

export interface TaskbarStatus {
  settings: TaskbarSettings;
  support: "unsupported" | "supported" | "limited";
  conflict: boolean;
  applyFailed: boolean;
}
