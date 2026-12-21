/**
 * Disk map colours: one small palette, keyed by what a file is.
 *
 * A file is drawn in its own category's colour. A folder is drawn in the colour
 * of the category that holds most of its bytes (the scan counts that per
 * folder), dimmed so files and folders stay apart at a glance. A folder the
 * scan has no breakdown for stays neutral rather than guessing.
 *
 * Plain TS with relative imports so `node --test` runs it untranspiled.
 */
import type { CategorySize, TreeChild, TreemapCategory } from "../types.ts";

/** Every category a file can have. `directory` is a kind, not a colour. */
export type FileCategory = Exclude<TreemapCategory, "directory">;

/** Legend order: big media first, the catch-all last. */
export const FILE_CATEGORIES: readonly FileCategory[] = [
  "video",
  "image",
  "audio",
  "archive",
  "code",
  "system",
  "other",
];

/** Jewel tones that sit beside the teal accent on the dark night-sky theme. */
export const PALETTE_DARK: Readonly<Record<FileCategory, string>> = {
  video: "#8b72d6",
  image: "#4fa77a",
  audio: "#d39a45",
  archive: "#c56a5c",
  code: "#4f8fd6",
  system: "#3d9aa8",
  other: "#737a8c",
};

/** Same hues, lifted for the light theme so dark labels stay readable. */
export const PALETTE_LIGHT: Readonly<Record<FileCategory, string>> = {
  video: "#c7b6f0",
  image: "#a8dcbf",
  audio: "#f0cf98",
  archive: "#ecb3a8",
  code: "#acc9f0",
  system: "#9fd5dc",
  other: "#c9cdd6",
};

/** The colour class a rectangle is painted with, or `null` for neutral. */
export function tintOf(
  child: Pick<TreeChild, "isDir" | "category" | "dominant">,
): FileCategory | null {
  const tint = child.isDir ? child.dominant : child.category;
  return tint && tint !== "directory" ? tint : null;
}

/** One legend row. */
export interface LegendRow {
  category: FileCategory;
  bytes: number;
  /** Share of the listed total, 0..1. */
  share: number;
}

/**
 * Legend rows for a folder's category breakdown: only categories with bytes,
 * largest first, each with its share of the whole.
 */
export function legendRows(sizes: readonly CategorySize[]): LegendRow[] {
  const total = sizes.reduce((sum, row) => sum + row.bytes, 0);
  return sizes
    .filter((row) => row.bytes > 0 && row.category !== "directory")
    .map((row) => ({
      category: row.category as FileCategory,
      bytes: row.bytes,
      share: total > 0 ? row.bytes / total : 0,
    }))
    .sort((a, b) => b.bytes - a.bytes);
}
