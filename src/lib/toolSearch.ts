/**
 * Sidebar "Search tools" (Ctrl+K): matches a tool's name, description, and
 * the extra words people use for it, so an old or casual name still finds it.
 *
 * Kept free of Svelte and `$lib` imports so `node --test` can run it directly.
 */

export interface ToolEntry {
  id: string;
  href: string;
  name: string;
  description: string;
  /** Sidebar group, such as "Desktop" or "Network"; shown beside the name and searched. */
  group?: string;
  /** Module icon name (see ModuleIcon). */
  icon?: string;
}

/** Other words for a tool, English and Turkish, beyond its name. */
export const TOOL_SYNONYMS: Record<string, readonly string[]> = {
  dashboard: ["home", "overview", "ana sayfa", "özet"],
  desktop: ["display", "screen", "monitor", "wallpaper", "taskbar", "brightness", "masaüstü", "ekran"],
  wallpaper: ["background", "animated", "live", "desktop", "duvar kağıdı", "arka plan", "hareketli"],
  "taskbar-style": ["taskbar", "translucent", "transparent", "blur", "acrylic", "görev çubuğu", "saydam"],
  displays: ["display", "screen", "monitor", "cast", "project", "win+p", "extend", "duplicate", "mirror", "second screen", "miracast", "ekran", "yansıt", "genişlet", "yinele", "ikinci ekran", "kablosuz"],
  notes: ["sticky", "note", "reminder", "todo", "to-do", "checklist", "memo", "post-it", "not", "yapışkan", "hatırlatıcı", "yapılacaklar", "liste"],
  "monitor-brightness": ["display", "screen", "monitor", "dim", "ddc", "contrast", "parlaklık", "ekran", "kontrast"],
  cleaner: ["junk", "temp", "disk cleaner", "clean-up", "cache", "çöp", "temizlik", "önbellek"],
  treemap: ["disk map", "space", "usage", "drive", "disk haritası", "alan", "sürücü"],
  duplicates: ["duplicate", "copies", "same files", "kopya", "yinelenen"],
  "empty-folders": ["empty", "folders", "boş klasör"],
  startup: ["autorun", "boot", "sign-in", "başlangıç", "açılış"],
  apps: ["installed", "programs", "store", "uygulamalar", "programlar"],
  uninstaller: ["uninstall", "remove", "leftovers", "kaldır", "artıklar"],
  "shutdown-timer": ["shutdown", "timer", "restart", "sleep", "kapat", "zamanlayıcı"],
  "keep-awake": ["sleep", "awake", "caffeine", "uyku", "uyanık"],
  hosts: ["hosts file", "block", "domain", "engelle"],
  dns: ["resolver", "dns server", "ad sunucusu"],
  network: ["wifi", "ip", "adapter", "ağ", "internet"],
  repair: ["repair kit", "sfc", "dism", "fix", "onar", "onarım"],
  "restore-point": ["restore", "backup", "snapshot", "geri yükleme", "yedek"],
  "legacy-panels": ["control panel", "classic", "denetim masası", "klasik"],
  "env-vars": ["environment", "path", "variables", "ortam değişkenleri"],
  tweaks: ["registry", "options", "privacy", "ince ayar", "gizlilik"],
  "context-menu": ["right click", "shell menu", "sağ tık", "bağlam menüsü"],
  "file-unlocker": ["locked", "in use", "unlock", "kilit", "kullanımda"],
  archiver: ["archive", "big files", "old files", "arşiv", "büyük dosyalar"],
  "scheduled-scan": ["schedule", "automatic", "zamanlanmış", "otomatik"],
  settings: ["preferences", "theme", "language", "hidden tools", "ayarlar", "tema", "dil"],
};

/** Lower case without accents, so "parlaklik" finds "parlaklık" and "İ" finds "i". */
export function fold(text: string): string {
  return text
    .toLocaleLowerCase("tr")
    .replaceAll("ı", "i")
    .normalize("NFD")
    .replace(/\p{M}/gu, "");
}

/**
 * Entries matching `query`, best first: name prefix, then name, then any
 * other word. A blank query returns nothing; the list shows only on typing.
 */
export function searchTools(query: string, entries: readonly ToolEntry[], limit = 8): ToolEntry[] {
  const needle = fold(query.trim());
  if (needle === "") return [];
  const scored: { entry: ToolEntry; score: number }[] = [];
  entries.forEach((entry, index) => {
    const name = fold(entry.name);
    const other = [entry.description, entry.group ?? "", ...(TOOL_SYNONYMS[entry.id] ?? [])].map(fold);
    const rank = name.startsWith(needle) ? 0 : name.includes(needle) ? 1 : other.some((word) => word.includes(needle)) ? 2 : -1;
    if (rank >= 0) scored.push({ entry, score: rank * 1000 + index });
  });
  return scored.sort((a, b) => a.score - b.score).slice(0, limit).map(({ entry }) => entry);
}
