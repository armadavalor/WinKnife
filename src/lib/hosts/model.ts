/**
 * Hosts editor model: parse, group, filter and edit a draft held as lines.
 *
 * Pure functions over `string[]` (the draft split on `\n`), so the page stays
 * responsive with 50k-line blocklists and every rule here is unit-tested. The
 * backend (`hosts_preview`) stays the authority on what may be saved; this
 * parser only decides how lines are shown and edited.
 */

/** One parsed line. `entry.on === false`: a commented-out entry. */
export type Row =
  | { kind: "blank" }
  | { kind: "comment"; text: string }
  | { kind: "entry"; on: boolean; ip: string; names: string[]; note: string | null }
  | { kind: "invalid" };

export type Filter = "all" | "custom" | "blocked" | "disabled";

/** A run of lines under one comment header (or none, at the top of the file). */
export interface Group {
  /** Stable across edits elsewhere: header text plus its occurrence number. */
  id: string;
  /** Header text without `#` decorations; null for lines before any header. */
  title: string | null;
  /** First line index (the header, when there is one). */
  start: number;
  /** One past the last line index. */
  end: number;
  /** Indices of entry and invalid lines, in order. */
  items: number[];
  /** Large enough to be a pasted blocklist rather than hand-written entries. */
  blocklist: boolean;
}

export interface ChangeSummary {
  added: number;
  removed: number;
  enabled: number;
  disabled: number;
}

/** Groups with at least this many entries count as blocklists. */
export const BLOCKLIST_MIN_ENTRIES = 20;
/** Targets that block a name instead of redirecting it. */
const BLOCK_TARGETS = new Set(["0.0.0.0", "127.0.0.1"]);
const IPV4 = /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(\.(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}$/;
// shortcut: loose IPv6 shape check; the backend validates exactly before save.
const IPV6 = /^[0-9a-f:.]*:[0-9a-f:.]*$/i;
const HOSTNAME = /^[A-Za-z0-9._-]{1,255}$/;

function isIp(token: string): boolean {
  const address = token.split("%")[0];
  return IPV4.test(address) || (address.includes(":") && IPV6.test(address));
}

function parseEntry(body: string): { ip: string; names: string[] } | null {
  const fields = body.trim().split(/\s+/);
  const [ip, ...names] = fields;
  if (!ip || !isIp(ip) || names.length === 0 || !names.every((n) => HOSTNAME.test(n))) return null;
  return { ip, names };
}

/** Classify one line; mirrors `parse_line` in modules/hosts.rs. */
export function parseLine(text: string): Row {
  const trimmed = text.trim();
  if (trimmed === "") return { kind: "blank" };
  if (trimmed.startsWith("#")) {
    const inner = trimmed.replace(/^#+/, "");
    const body = inner.split("#")[0];
    const entry = body.trim() === "" ? null : parseEntry(body);
    if (entry) {
      const note = inner.includes("#") ? inner.slice(inner.indexOf("#") + 1).trim() : null;
      return { kind: "entry", on: false, ...entry, note };
    }
    return { kind: "comment", text: inner.trim() };
  }
  const hash = trimmed.indexOf("#");
  const body = hash < 0 ? trimmed : trimmed.slice(0, hash);
  const entry = parseEntry(body);
  if (!entry) return { kind: "invalid" };
  return { kind: "entry", on: true, ...entry, note: hash < 0 ? null : trimmed.slice(hash + 1).trim() };
}

const cache = new Map<string, Row>();
const CACHE_LIMIT = 200_000;

function parseCached(line: string): Row {
  let row = cache.get(line);
  if (row === undefined) {
    if (cache.size > CACHE_LIMIT) cache.clear();
    row = parseLine(line);
    cache.set(line, row);
  }
  return row;
}

/** Parse every line, reusing earlier results for unchanged text. */
export function parseAll(lines: readonly string[]): Row[] {
  return lines.map(parseCached);
}

function headerTitle(rows: readonly Row[], start: number, end: number): string | null {
  for (let i = start; i < end; i++) {
    const row = rows[i];
    if (row.kind !== "comment") continue;
    const title = row.text.replace(/^[\s=*~_-]+|[\s=*~_-]+$/g, "");
    if (/\p{L}|\d/u.test(title)) return title;
  }
  return null;
}

/**
 * Split the file into groups: a run of plain comment lines starts a group and
 * the entries after it belong to it until the next comment run.
 */
export function buildGroups(rows: readonly Row[]): Group[] {
  const groups: Group[] = [];
  const seen = new Map<string, number>();
  let i = 0;
  while (i < rows.length) {
    const start = i;
    while (i < rows.length && rows[i].kind === "comment") i++;
    const headerEnd = i;
    const items: number[] = [];
    while (i < rows.length && rows[i].kind !== "comment") {
      const kind = rows[i].kind;
      if (kind === "entry" || kind === "invalid") items.push(i);
      i++;
    }
    const title = headerEnd > start ? headerTitle(rows, start, headerEnd) : null;
    const key = title ?? (headerEnd > start ? "#" : "");
    const nth = (seen.get(key) ?? 0) + 1;
    seen.set(key, nth);
    groups.push({
      id: `${key}\u0000${nth}`,
      title,
      start,
      end: i,
      items,
      blocklist: items.length >= BLOCKLIST_MIN_ENTRIES,
    });
  }
  return groups.filter((group) => group.items.length > 0);
}

/** Does `row` pass `filter` and contain `query` (already lower-cased)? */
export function matches(row: Row, custom: boolean, filter: Filter, query: string): boolean {
  if (row.kind !== "entry") return row.kind === "invalid" && filter === "all" && query === "";
  if (filter === "custom" && !custom) return false;
  if (filter === "blocked" && !BLOCK_TARGETS.has(row.ip)) return false;
  if (filter === "disabled" && row.on) return false;
  if (query === "") return true;
  return (
    row.ip.toLowerCase().includes(query) ||
    row.names.some((name) => name.toLowerCase().includes(query)) ||
    (row.note?.toLowerCase().includes(query) ?? false)
  );
}

/** One row of the virtual list. `items` are the group's matching line indices. */
export type ViewItem =
  | { type: "group"; group: Group; items: number[]; open: boolean }
  | { type: "line"; index: number; group: Group };

/**
 * Flatten groups into list rows. Without a search or filter, blocklists start
 * collapsed and small groups open; `toggled` flips that per group id. While
 * searching or filtering, groups with matches open (toggled still collapses).
 */
export function flatten(
  rows: readonly Row[],
  groups: readonly Group[],
  filter: Filter,
  query: string,
  toggled: ReadonlySet<string>,
): ViewItem[] {
  const q = query.trim().toLowerCase();
  const narrowing = filter !== "all" || q !== "";
  const out: ViewItem[] = [];
  for (const group of groups) {
    const items = group.items.filter((index) => matches(rows[index], !group.blocklist, filter, q));
    if (items.length === 0) continue;
    const open = (narrowing || !group.blocklist) !== toggled.has(group.id);
    out.push({ type: "group", group, items, open });
    if (open) for (const index of items) out.push({ type: "line", index, group });
  }
  return out;
}

export interface Stats {
  entries: number;
  custom: number;
  blocklist: number;
  disabled: number;
  blocked: number;
  invalid: number;
}

export function stats(rows: readonly Row[], groups: readonly Group[]): Stats {
  const result: Stats = { entries: 0, custom: 0, blocklist: 0, disabled: 0, blocked: 0, invalid: 0 };
  for (const group of groups) {
    for (const index of group.items) {
      const row = rows[index];
      if (row.kind === "invalid") {
        result.invalid++;
        continue;
      }
      if (row.kind !== "entry") continue;
      result.entries++;
      if (group.blocklist) result.blocklist++;
      else result.custom++;
      if (!row.on) result.disabled++;
      if (BLOCK_TARGETS.has(row.ip)) result.blocked++;
    }
  }
  return result;
}

/* ----------------------------------------------------------------- edits */

/** Turn the entries at `indices` on or off; other lines are left alone. */
export function setEnabled(lines: readonly string[], indices: Iterable<number>, on: boolean): string[] {
  const next = lines.slice();
  for (const index of indices) {
    const row = parseCached(next[index]);
    if (row.kind !== "entry" || row.on === on) continue;
    next[index] = on ? next[index].replace(/^\s*#+\s?/, "") : `# ${next[index]}`;
  }
  return next;
}

/** Drop the lines at `indices`. */
export function removeLines(lines: readonly string[], indices: Iterable<number>): string[] {
  const drop = new Set(indices);
  return lines.filter((_, index) => !drop.has(index));
}

/** Drop a whole group, header included. */
export function removeGroup(lines: readonly string[], group: Group): string[] {
  return [...lines.slice(0, group.start), ...lines.slice(group.end)];
}

export function replaceLine(lines: readonly string[], index: number, text: string): string[] {
  const next = lines.slice();
  next[index] = text;
  return next;
}

/**
 * Insert an entry where hand-written entries live: before the first blocklist
 * group, else at the end (before the file's final newline).
 */
export function insertEntry(lines: readonly string[], groups: readonly Group[], text: string): string[] {
  const firstList = groups.find((group) => group.blocklist);
  let at = firstList ? firstList.start : lines.length;
  if (!firstList && lines.length > 0 && lines[lines.length - 1] === "") at = lines.length - 1;
  return [...lines.slice(0, at), text, ...lines.slice(at)];
}

/* ------------------------------------------------------------- summary */

function entryKey(row: Row): string | null {
  return row.kind === "entry" ? `${row.ip} ${row.names.join(" ")}` : null;
}

function tally(lines: readonly string[]): Map<string, { on: number; off: number }> {
  const counts = new Map<string, { on: number; off: number }>();
  for (const row of parseAll(lines)) {
    const key = entryKey(row);
    if (key === null || row.kind !== "entry") continue;
    const count = counts.get(key) ?? { on: 0, off: 0 };
    if (row.on) count.on++;
    else count.off++;
    counts.set(key, count);
  }
  return counts;
}

/** What Save would change, counted in entries: "+2 added, 1 disabled". */
export function summarize(before: readonly string[], after: readonly string[]): ChangeSummary {
  const a = tally(before);
  const b = tally(after);
  const summary: ChangeSummary = { added: 0, removed: 0, enabled: 0, disabled: 0 };
  for (const key of new Set([...a.keys(), ...b.keys()])) {
    const x = a.get(key) ?? { on: 0, off: 0 };
    const y = b.get(key) ?? { on: 0, off: 0 };
    const total = y.on + y.off - (x.on + x.off);
    if (total > 0) summary.added += total;
    else summary.removed -= total;
    // Of the entries present on both sides, how many changed state.
    const shared = Math.min(x.on + x.off, y.on + y.off);
    const flippedOff = Math.max(0, Math.min(shared, x.on - y.on));
    const flippedOn = Math.max(0, Math.min(shared, y.on - x.on));
    summary.disabled += flippedOff;
    summary.enabled += flippedOn;
  }
  return summary;
}
