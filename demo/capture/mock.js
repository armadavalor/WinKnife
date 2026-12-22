// Fake WinKnife backend for the demo recordings. Every name, path and size is invented.
(() => {
  const GB = 1024 ** 3;
  const MB = 1024 ** 2;
  const HOME = "C:\\Users\\Demo";
  const LOCAL = `${HOME}\\AppData\\Local`;
  const ago = (days) => new Date(Date.now() - days * 864e5).toISOString();

  const modules = [
    ["cleaner", "Disk Cleaner", "broom", "cleanup"],
    ["duplicates", "Duplicate Finder", "copies", "cleanup"],
    ["empty-folders", "Empty Folders", "folder", "cleanup"],
    ["scheduled-scan", "Scheduled Scan", "clock", "cleanup"],
    ["treemap", "Disk map", "treemap", "files"],
    ["file-unlocker", "File Unlocker", "unlock", "files"],
    ["archiver", "Big-File Archiver", "archive", "files"],
    ["wallpaper", "Live wallpaper", "app-window", "system"],
    ["taskbar-style", "Taskbar style", "settings", "system"],
    ["displays", "Displays", "monitor", "system"],
    ["monitor-brightness", "Monitor brightness", "panels", "system"],
    ["notes", "Sticky notes", "note", "system"],
    ["tweaks", "Tweaks", "settings", "system"],
    ["context-menu", "Context menu", "menu", "system"],
    ["env-vars", "Environment Variables", "env", "system"],
    ["legacy-panels", "Legacy Panels", "panels", "system"],
    ["repair", "Repair Kit", "wrench", "system"],
    ["restore-point", "Restore Point", "restore", "system"],
    ["startup", "Startup", "rocket", "apps"],
    ["apps", "Installed Apps", "apps", "apps"],
    ["uninstaller", "Uninstaller leftovers", "leftovers", "apps"],
    ["network", "Network", "network", "network"],
    ["dns", "DNS switcher", "dns", "network"],
    ["hosts", "Hosts File", "hosts", "network"],
    ["shutdown-timer", "Shutdown Timer", "power", "power"],
    ["keep-awake", "Keep Awake", "coffee", "power"],
  ].map(([id, name, icon, category]) => ({id, name, description: name, icon, category, capabilities: {hasScan: true, hasExecute: true, hasSettings: false}}));

  const drives = [
    {root: "C:\\", label: "Windows", totalBytes: 476 * GB, freeBytes: 41.2 * GB, kind: "fixed"},
    {root: "D:\\", label: "Media", totalBytes: 1863 * GB, freeBytes: 612 * GB, kind: "fixed"},
  ];

  // The reasons are the ones in rules/*.json.
  const found = [
    ["safe", "browser-cache", "Browser Caches", `${LOCAL}\\Google\\Chrome\\User Data\\Default\\Cache`, 2.41 * GB, "Chrome's web cache. Chrome refills it as you browse; your history, cookies and saved passwords live elsewhere and are not touched."],
    ["safe", "browser-cache", "Browser Caches", `${LOCAL}\\Microsoft\\Edge\\User Data\\Default\\Cache`, 1.12 * GB, "Edge's web cache. Edge refills it as you browse; your history, cookies and saved passwords live elsewhere and are not touched."],
    ["safe", "browser-cache", "Browser Caches", `${LOCAL}\\Mozilla\\Firefox\\Profiles\\demo\\cache2`, 640 * MB, "Firefox's web cache. Firefox refills it as you browse; your profile, bookmarks and logins live elsewhere and are not touched."],
    ["safe", "dev-caches", "Developer Tool Caches", `${LOCAL}\\npm-cache\\_cacache`, 3.08 * GB, "npm's package cache. Everything here can be downloaded again, but your next install will be slower and will need a network connection."],
    ["safe", "dev-caches", "Developer Tool Caches", `${HOME}\\.cargo\\registry\\cache`, 1.74 * GB, "Cargo's downloaded crate archives. Cargo re-fetches them on the next build that needs them, so this costs build time rather than data."],
    ["safe", "windows-temp", "Windows Temp Files", `${LOCAL}\\Temp\\setup-8841.tmp`, 512 * MB, "Temporary file older than 24 hours in your temp folder; applications recreate these as needed."],
    ["needsReview", "old-downloads", "Old Downloads", `${HOME}\\Downloads\\linux-mint-22.iso`, 2.83 * GB, "Nothing has opened this in your Downloads folder for over 180 days. Downloads are your files, so this is never treated as safe to remove — look before you decide."],
  ];
  const findings = found.map(([, packId, packName, path, sizeBytes], i) => ({id: `f${i}`, module: "cleaner", path, kind: "directory", sizeBytes: Math.round(sizeBytes), created: ago(90), modified: ago(3), accessed: ago(2), meta: {packId, packName, ruleId: `r${i}`}}));
  const recommendations = found.map(([risk, packId, , , sizeBytes, reason], i) => ({id: `r${i}`, findingIds: [`f${i}`], risk, confidence: 0.95, action: "quarantine", reason, savingsBytes: Math.round(sizeBytes), justification: {kind: "rule", packId, ruleId: `r${i}`}}));
  const scan = {scanId: "s1", module: "cleaner", findings, recommendations, skippedRules: [], cancelled: false};
  const sum = (risk) => recommendations.filter((r) => r.risk === risk).reduce((n, r) => n + r.savingsBytes, 0);

  const entry = (parent, name, sizeGb, category, dir = true) => ({
    path: `${parent}\\${name}`.replace("\\\\", "\\"), name, sizeBytes: Math.round(sizeGb * GB), sized: true, isDir: dir, isLink: false,
    category: dir ? "directory" : category, itemCount: 40, modified: ago(20), fileCount: Math.round(sizeGb * 730), dominant: dir ? category : null,
  });
  const level = (path, breadcrumb, children, categories) => ({
    path, totalBytes: children.reduce((n, c) => n + c.sizeBytes, 0), sized: true, readable: true, children, folded: 0, unreadableBelow: 0, compressedBelow: 0,
    fileCount: children.reduce((n, c) => n + c.fileCount, 0), categoryBytes: categories.map(([category, gb]) => ({category, bytes: Math.round(gb * GB)})), breadcrumb,
  });
  const D = "D:";
  const levels = {
    "D:\\": level("D:\\", ["D:\\"], [
      entry(D, "Recordings", 412, "video"), entry(D, "Games", 318, "other"), entry(D, "Photos", 186, "image"), entry(D, "Projects", 121, "code"),
      entry(D, "Backups", 98, "archive"), entry(D, "Music", 54, "audio"), entry(D, "VMs", 36, "system"), entry(D, "Installers", 17, "archive"), entry(D, "Scans", 9, "image"),
    ], [["video", 412], ["other", 318], ["image", 195], ["code", 121], ["archive", 115], ["audio", 54], ["system", 36]]),
    "D:\\Recordings": level("D:\\Recordings", ["D:\\", "D:\\Recordings"], [
      entry("D:\\Recordings", "raw-take-04.mkv", 128, "video", false), entry("D:\\Recordings", "Stream archive", 96, "video"), entry("D:\\Recordings", "raw-take-03.mkv", 71, "video", false),
      entry("D:\\Recordings", "Exports", 48, "video"), entry("D:\\Recordings", "Screen captures", 31, "video"), entry("D:\\Recordings", "Thumbnails", 17, "image"),
      entry("D:\\Recordings", "voiceover.wav", 12, "audio", false), entry("D:\\Recordings", "project-files.zip", 9, "archive", false),
    ], [["video", 374], ["image", 17], ["audio", 12], ["archive", 9]]),
  };
  const cached = {root: "D:\\", scannedAt: ago(0), totalBytes: levels["D:\\"].totalBytes, fileCount: 913220, dirCount: 48110, unreadableDirs: 0, complete: true};

  const place = (x, width, height, hz) => ({x, y: 0, width, height, refresh: [hz, 1]});
  const screens = [
    {id: "a", name: "Studio 27", internal: false, on: place(0, 2560, 1440, 144)},
    {id: "b", name: "Side 24", internal: false, on: place(2560, 1920, 1080, 60)},
  ];

  const state = (window.__state = {
    topology: "internal",
    monitors: [
      {id: "a", name: "Studio 27", percent: 82, contrastPercent: null},
      {id: "b", name: "Side 24", percent: 82, contrastPercent: null},
    ],
    taskbar: {enabled: false, mode: "clear", rgba: [32, 32, 32, 192], maximizedMode: null},
    wallpaper: {preferences: {enabled: false, packageId: "clouds", fps: 30, pauseOnBattery: true}, packages: [{id: "clouds", name: "Engraved clouds", layout: "virtual-desktop"}]},
    batches: [],
    note: {
      id: "x", text: "", marks: [], paper: "straw", layer: "normal", folded: false, remindAt: null, due: false, app: null, image: null, size: [300, 280], open: true, trashedAt: null, updatedAt: 0,
      style: {font: "", fontSize: 15, lineSpacing: 145, opacity: 100, color: null, ink: null},
    },
    ...window.__given,
  });

  const callbacks = new Map();
  const listeners = [];
  let next = 1;
  /** Send a backend event to the page. */
  window.__emit = (event, payload) => listeners.filter((l) => l.event === event).forEach((l) => callbacks.get(l.handler)?.({event, id: l.id, payload}));
  /** Commands named here wait until `__release(name)`. */
  window.__held = new Set();
  const waiting = {};
  window.__release = (name) => (__held.delete(name), waiting[name]?.());

  const batch = () => ({batchId: "b1", itemCount: 6, sizeBytes: sum("safe"), quarantinedAt: new Date().toISOString(), purgeAfter: ago(-7)});
  const held = () => ({itemCount: state.batches.reduce((n, b) => n + b.itemCount, 0), totalBytes: state.batches.reduce((n, b) => n + b.sizeBytes, 0), unreadableRows: 0});

  const commands = {
    elevation_status: () => false,
    list_modules: () => modules,
    dashboard_summary: () => ({
      modules: [{module: "cleaner", lastScan: {module: "cleaner", startedAt: ago(6), finishedAt: ago(6), findingCount: 38, reclaimableBytes: 9.5 * GB, status: "completed"}}],
      quarantine: held(), timer: {active: null, dryRun: false}, drives,
    }),
    start_scan: () => scan,
    scan_summary: () => ({safeBytes: sum("safe"), reviewBytes: sum("needsReview"), blockedItems: 0}),
    execute: ({recommendationIds = []}) => {
      state.batches = [batch()];
      return {batchId: "b1", reclaimedBytes: sum("safe"), items: recommendationIds.map((id) => ({recommendationId: id, findingId: id.replace("r", "f"), path: "", outcome: {status: "succeeded"}, reclaimedBytes: 0}))};
    },
    get_settings: () => ({cleaner: {packs: []}, duplicates: {minSizeBytes: 0, roots: []}, quarantine: {retentionDays: 7, maxBytes: 20 * GB}}),
    quarantine_list: () => state.batches,
    quarantine_stats: held,
    quarantine_batch_items: () => findings.slice(0, 6).map((f, i) => ({id: `q${i}`, batchId: "b1", originalPath: f.path, quarantinePath: "", sizeBytes: f.sizeBytes, quarantinedAt: ago(0), purgeAfter: ago(-7), restoredAt: null})),
    quarantine_restore: () => {
      state.batches = [];
      return {restored: findings.slice(0, 6).map((f, i) => ({itemId: `q${i}`, restoredTo: f.path, renamed: false})), failed: [], cancelled: false};
    },
    treemap_drives: () => [drives[1], drives[0]],
    treemap_cached: ({root}) => (root === "D:\\" ? cached : null),
    treemap_children: ({path}) => levels[path],
    displays_view: () => {
      const on = {internal: ["a"], external: ["b"], extend: ["a", "b"], clone: ["a", "b"]}[state.topology];
      return {
        displays: screens.map((s) => ({id: s.id, name: s.name, internal: s.internal, placement: on.includes(s.id) ? s.on : null})),
        topology: state.topology,
        presets: [{id: "p1", name: "Work", available: true, current: state.topology === "extend"}, {id: "p2", name: "Movie night", available: true, current: false}],
        canUndo: state.topology !== "internal",
      };
    },
    displays_change: ({change}) => {
      if (change.kind === "topology") state.topology = change.topology;
      return true;
    },
    monitor_brightness_list: () => state.monitors.map((m, i) => ({...m, number: i + 1, internal: false, connectionKnown: true, ddcResponded: true, brightnessRange: {min: 0, current: m.percent, max: 100}, contrastRange: null})),
    monitor_brightness_set: ({id, percent}) => (state.monitors.find((m) => m.id === id).percent = percent),
    monitor_brightness_profiles: () => ({profiles: [], canUndo: false}),
    monitor_brightness_capabilities: () => null,
    taskbar_style_get: () => ({settings: state.taskbar, support: "supported", conflict: false, applyFailed: false}),
    taskbar_style_set: ({options}) => ({settings: (state.taskbar = options), support: "supported", conflict: false, applyFailed: false}),
    wallpaper_get: () => state.wallpaper,
    wallpaper_thumbnail: () => state.picture ?? null,
    wallpaper_save: ({preferences}) => ((state.wallpaper = {...state.wallpaper, preferences}), state.wallpaper),
    autostart_get: () => false,
    close_behavior_get: () => "ask",
    notes_list: () => [],
    notes_menu_get: () => false,
    note_get: () => structuredClone(state.note),
    note_edit: ({content}) => void Object.assign(state.note, content),
    note_apps: () => [],
    note_fonts: () => [],
    scheduled_scan_get: () => ({settings: {frequency: {kind: "off"}, hour: 9, minute: 0, autoQuarantine: false}, lastReport: null}),
    update_check_state: () => ({enabled: true, prompted: true, notice: null}),
    keep_awake_status: () => ({active: false, deadline: null, display: false}),
    shutdown_status: () => ({active: null, dryRun: false}),
    "plugin:window|is_maximized": () => false,
  };

  window.__TAURI_INTERNALS__ = {
    metadata: {currentWindow: {label: window.__label}, currentWebview: {label: window.__label, windowLabel: window.__label}},
    transformCallback: (callback) => (callbacks.set(next, callback), next++),
    unregisterCallback: (id) => callbacks.delete(id),
    invoke: async (name, args = {}) => {
      if (name === "plugin:event|listen") return listeners.push({event: args.event, handler: args.handler, id: listeners.length + 1});
      if (window.__held.has(name)) await new Promise((resolve) => (waiting[name] = resolve));
      return structuredClone(commands[name]?.(args) ?? null);
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener: () => {}};
})();
