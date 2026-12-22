/**
 * What a sticky note does with its text: checklists, sums and formatting. The
 * text itself stays plain; formatting is a list of ranges beside it.
 *
 * Kept free of Svelte and `$lib` imports so `node --test` can run it directly.
 */

/** Paper and ink per colour. */
export const PAPERS = {
  straw: { paper: "#f3e4a6", ink: "#33290c" },
  shell: { paper: "#f2c9bc", ink: "#3d1d13" },
  sage: { paper: "#c9d8b6", ink: "#1f2c12" },
  sky: { paper: "#bbd8e2", ink: "#10292f" },
  lilac: { paper: "#d5cbe3", ink: "#291c3a" },
  ink: { paper: "#2c313a", ink: "#ece7dc" },
} as const;

export type Paper = keyof typeof PAPERS;

/** The look of a new installation, as in `modules/notes.rs`. */
export const DEFAULT_STYLE = {
  font: "",
  fontSize: 15,
  lineSpacing: 145,
  opacity: 100,
  color: null as string | null,
  ink: null as string | null,
};

/** The luminance at which black and white text are equally readable (WCAG). */
const MIDDLE = 0.179;

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((at) => {
    const part = parseInt(hex.slice(at, at + 2), 16) / 255;
    return part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** Background and text colour of a note; on an own background, readable text. */
export function colorsOf(note: { paper: Paper; style: { color: string | null; ink: string | null } }) {
  const { color, ink } = note.style;
  const paper = color ?? PAPERS[note.paper].paper;
  const dark = luminance(paper) < MIDDLE;
  const readable = color ? (dark ? "#f7f5f0" : "#1b1a17") : PAPERS[note.paper].ink;
  return { paper, ink: ink ?? readable, dark };
}

export const OPEN = "☐";
export const DONE = "☑";

const CHECKBOX = /^(\s*)([☐☑])( ?)/;

export interface NoteLine {
  text: string;
  /** Length of the indent and checkbox in front of the words. */
  box: number;
  /** Null for a line without a checkbox. */
  done: boolean | null;
  /** The result to show after a line that ends in `=`. */
  result: string | null;
}

/** The lines of a note, each with its checkbox state and sum. */
export function readLines(text: string, locale: string): NoteLine[] {
  return text.split("\n").map((line) => {
    const box = CHECKBOX.exec(line);
    return { text: line, box: box?.[0].length ?? 0, done: box ? box[2] === DONE : null, result: sumOf(line, locale) };
  });
}

/** How much of the checklist is done; null when there is none. */
export function progress(lines: readonly NoteLine[]): { done: number; total: number } | null {
  const boxes = lines.filter((line) => line.done !== null);
  if (boxes.length === 0) return null;
  return { done: boxes.filter((line) => line.done).length, total: boxes.length };
}

/** Replace `start`..`end` of the text with `insert`; the caret lands at `caret`. */
export interface TextEdit {
  start: number;
  end: number;
  insert: string;
  caret: number;
}

function lineAt(text: string, position: number): { start: number; end: number; line: string } {
  const start = position === 0 ? 0 : text.lastIndexOf("\n", position - 1) + 1;
  const next = text.indexOf("\n", position);
  const end = next === -1 ? text.length : next;
  return { start, end, line: text.slice(start, end) };
}

/** Tick or untick the line at `position`; a plain line becomes a task. */
export function toggleLine(text: string, position: number): TextEdit {
  const { start, line } = lineAt(text, position);
  const box = CHECKBOX.exec(line);
  if (!box) {
    const indent = start + (/^\s*/.exec(line)?.[0].length ?? 0);
    return { start: indent, end: indent, insert: `${OPEN} `, caret: Math.max(position, indent) + 2 };
  }
  const at = start + box[1].length;
  return { start: at, end: at + 1, insert: box[2] === DONE ? OPEN : DONE, caret: position };
}

/** Enter inside a list starts the next task; on an empty task it ends the list. */
export function enter(text: string, position: number): TextEdit | null {
  const { start, end, line } = lineAt(text, position);
  const box = CHECKBOX.exec(line);
  if (!box || position < start + box[0].length) return null;
  if (line.slice(box[0].length).trim() === "") return { start, end, insert: "", caret: start };
  const insert = `\n${box[1]}${OPEN} `;
  return { start: position, end: position, insert, caret: position + insert.length };
}

/** `[]`, `[ ]` or `[x]` and a space at the start of a line become a checkbox. */
export function typedBox(text: string, position: number): TextEdit | null {
  const { start } = lineAt(text, position);
  const typed = /^(\s*(?:- )?)\[([ xX]?)\] $/.exec(text.slice(start, position));
  if (!typed) return null;
  const at = start + /^\s*/.exec(typed[1])![0].length;
  return { start: at, end: position, insert: `${typed[2].trim() ? DONE : OPEN} `, caret: at + 2 };
}

/* -------------------------------------------------------------------------
 * Formatting
 * ---------------------------------------------------------------------- */

/** Colours by name, for light and for dark paper: readable on every paper. */
export const INKS = {
  red: ["#a31515", "#ff9d94"],
  orange: ["#7f3f00", "#ffb870"],
  green: ["#17572a", "#8fd99a"],
  blue: ["#174291", "#9cc3ff"],
  purple: ["#6a2596", "#d8b4ff"],
} as const;

export const HIGHLIGHTS = {
  yellow: ["#ffd60a", "#6b5600"],
  orange: ["#ffb14a", "#7d4212"],
  green: ["#8fdc6f", "#1f6236"],
  blue: ["#7cc4ff", "#235089"],
  pink: ["#ff9ec4", "#84305a"],
} as const;

/** Line spacing of single lines, next to the spacing of the whole note. */
export const SPACINGS = ["tight", "wide", "wider"] as const;

export type MarkKind = "bold" | "heading" | "ink" | "highlight" | "spacing";

/** Part of the text with a look; ranges of one kind never overlap. */
export interface Mark {
  from: number;
  to: number;
  kind: MarkKind;
  /** A name from the lists above; `on` where there is nothing to choose. */
  value: string;
}

/** Whether a kind formats whole lines. */
export function isLineMark(kind: MarkKind): boolean {
  return kind === "heading" || kind === "spacing";
}

/** Give `from`..`to` a look of one kind, or take it away with null. */
export function setMark(marks: readonly Mark[], from: number, to: number, kind: MarkKind, value: string | null): Mark[] {
  // A line format ends before the line break, or it would reach the next line.
  const gap = isLineMark(kind) ? 1 : 0;
  const next = marks.flatMap((mark) =>
    mark.kind !== kind || mark.to <= from || mark.from >= to
      ? [mark]
      : [{ ...mark, to: from - gap }, { ...mark, from: to + gap }].filter((part) => part.from < part.to),
  );
  if (value !== null && from < to) next.push({ from, to, kind, value });
  return joined(next);
}

/** Ranges that touch and look the same become one; of two that overlap, the first wins. */
function joined(marks: Mark[]): Mark[] {
  const result: Mark[] = [];
  for (const mark of marks.sort((a, b) => a.kind.localeCompare(b.kind) || a.from - b.from)) {
    const last = result.at(-1);
    if (!last || last.kind !== mark.kind || last.to < mark.from) result.push(mark);
    else if (last.value === mark.value) result[result.length - 1] = { ...last, to: Math.max(last.to, mark.to) };
    else {
      const from = last.to + (isLineMark(mark.kind) ? 1 : 0);
      if (from < mark.to) result.push({ ...mark, from });
    }
  }
  return result;
}

/** The look all of `from`..`to` has in common, apart from blanks; else null. */
export function markOver(text: string, marks: readonly Mark[], from: number, to: number, kind: MarkKind): string | null {
  const over = marks.filter((mark) => mark.kind === kind && mark.from < to && mark.to > from).sort((a, b) => a.from - b.from);
  if (over.length === 0 || over.some((mark) => mark.value !== over[0].value)) return null;
  let at = from;
  for (const mark of [...over, { from: to, to }]) {
    if (text.slice(at, mark.from).trim() !== "") return null;
    at = mark.to;
  }
  return over[0].value;
}

/**
 * Move ranges along with an edit. Letters typed right behind a range join it, a
 * blank ends it: correcting the last word keeps its look, writing on does not
 * spread it. With `text`, the edited text, line formats cover whole lines again.
 */
export function mapMarks(
  marks: readonly Mark[],
  changes: { mapPos(position: number, side: number): number },
  text?: string,
): Mark[] {
  const moved = marks.flatMap((mark) => {
    let from = changes.mapPos(mark.from, 1);
    let to = changes.mapPos(mark.to, -1);
    if (from >= to) return [];
    if (text !== undefined) {
      to += /^\S*/.exec(text.slice(to, changes.mapPos(mark.to, 1)))![0].length;
      if (isLineMark(mark.kind)) {
        from = lineAt(text, from).start;
        to = lineAt(text, to).end;
      }
    }
    return [{ ...mark, from, to }];
  });
  // Joining lines can bring two line formats together.
  return joined(moved);
}

/* -------------------------------------------------------------------------
 * Sums
 * ---------------------------------------------------------------------- */

/** The result for a line that ends in a calculation and `=`, such as `Rent 1250 * 12 =`. */
export function sumOf(line: string, locale: string): string | null {
  const match = /([\d.,\s+\-*/×÷−^%()]+)=\s*$/.exec(line);
  if (!match) return null;
  let source = match[1];
  if (match.index > 0) {
    // After words: a dash with a space is a separator, and a sum that starts
    // with another operator belongs to something this line only names.
    if (!/^\s/.test(source) && !line.slice(0, match.index).endsWith(":")) return null;
    source = source.replace(/^\s*[-−]\s+/, "");
    if (/^\s*[+*/×÷^%]/.test(source)) return null;
  }
  const value = calculate(source, locale);
  if (value === null) return null;
  return new Intl.NumberFormat(locale, { maximumFractionDigits: 6 }).format(value);
}

/**
 * Work out `+ - * / ^ %` and brackets. A percentage after plus or minus is
 * taken of what stands before it, as on a pocket calculator: `200 + 10%` is
 * 220. Null when it is not a calculation or has no finite result.
 */
export function calculate(source: string, locale: string): number | null {
  const tokens = source.match(/\d[\d.,]*|[.,]\d+|\S/g) ?? [];
  // A number on its own is not a sum.
  if (!tokens.some((token) => /^[+\-−*/×÷^%]$/.test(token))) return null;
  let at = 0;

  const take = (...wanted: string[]) => (wanted.includes(tokens[at]) ? tokens[at++] : undefined);

  function primary(): number {
    if (take("(")) {
      const value = sum();
      if (!take(")")) throw new SyntaxError();
      return value;
    }
    return parseNumber(tokens[at++] ?? "", locale);
  }

  function power(): number {
    const base = primary();
    return take("^") ? base ** unary() : base;
  }

  function unary(): number {
    if (take("-", "−")) return -unary();
    return take("+") ? unary() : power();
  }

  /** `bare` is set when the whole term is one percentage. */
  function product(): { value: number; bare: boolean } {
    let value = unary();
    let bare = false;
    if (take("%")) {
      value /= 100;
      bare = true;
    }
    for (let operator = take("*", "×", "/", "÷"); operator; operator = take("*", "×", "/", "÷")) {
      let right = unary();
      if (take("%")) right /= 100;
      value = operator === "*" || operator === "×" ? value * right : value / right;
      bare = false;
    }
    return { value, bare };
  }

  function sum(): number {
    let total = product().value;
    for (let operator = take("+", "-", "−"); operator; operator = take("+", "-", "−")) {
      const right = product();
      const amount = right.bare ? total * right.value : right.value;
      total = operator === "+" ? total + amount : total - amount;
    }
    return total;
  }

  try {
    const value = sum();
    if (at !== tokens.length || !Number.isFinite(value)) return null;
    // 0.1 + 0.2 is 0.3 on paper.
    return Number(value.toPrecision(12));
  } catch {
    return null;
  }
}

/** Reads `1.250,50` in Turkish and `1,250.50` in English; a lone comma or point is a decimal. */
function parseNumber(token: string, locale: string): number {
  const [group, decimal] = locale.startsWith("tr") ? [".", ","] : [",", "."];
  const grouped = new RegExp(`^\\d{1,3}(\\${group}\\d{3})+(\\${decimal}\\d+)?$`);
  const plain = grouped.test(token) ? token.replaceAll(group, "") : token;
  const value = plain.replace(",", ".");
  if (!/^(\d+\.?\d*|\.\d+)$/.test(value)) throw new SyntaxError();
  return Number(value);
}
