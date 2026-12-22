/**
 * The editor inside a sticky note. CodeMirror keeps the text plain and draws
 * the rest on top: formatting (`Mark`), struck tasks and results. Undo covers
 * text and formatting alike.
 */
import { history, historyKeymap, insertNewline, invertedEffects, isolateHistory, standardKeymap } from "@codemirror/commands";
import { EditorState, StateEffect, StateField, type Range } from "@codemirror/state";
import { Decoration, EditorView, keymap, placeholder, WidgetType, type DecorationSet } from "@codemirror/view";

import { enter, isLineMark, mapMarks, readLines, setMark, toggleLine, typedBox, type Mark, type MarkKind, type TextEdit } from "$lib/notes";

/** Mirrored in `modules/notes.rs`. */
const MAX_TEXT = 60_000;

const setMarks = StateEffect.define<Mark[]>({ map: (marks, changes) => mapMarks(marks, changes) });

export const marksField = StateField.define<Mark[]>({
  create: () => [],
  update(marks, tr) {
    let next = tr.docChanged && marks.length > 0 ? mapMarks(marks, tr.changes, tr.newDoc.toString()) : marks;
    for (const effect of tr.effects) if (effect.is(setMarks)) next = effect.value;
    return next;
  },
});

/** Also after a deletion: undo brings the words back with their formatting. */
const undoMarks = invertedEffects.of((tr) => {
  const before = tr.startState.field(marksField);
  return before === tr.state.field(marksField) ? [] : [setMarks.of(before)];
});

class Result extends WidgetType {
  constructor(private readonly value: string) {
    super();
  }
  override eq(other: Result) {
    return other.value === this.value;
  }
  override toDOM() {
    const span = document.createElement("span");
    span.className = "result";
    span.textContent = this.value;
    return span;
  }
}

const BOX = Decoration.mark({ class: "box" });
const DONE = Decoration.mark({ class: "done" });

function decorate(state: EditorState, locale: string): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  let at = 0;
  for (const { text, box, done, result } of readLines(state.doc.toString(), locale)) {
    const end = at + text.length;
    if (box > 0) {
      const sign = at + text.search(/\S/);
      ranges.push(BOX.range(sign, sign + 1));
      if (done && at + box < end) ranges.push(DONE.range(at + box, end));
    }
    if (result) ranges.push(Decoration.widget({ widget: new Result(result), side: 1 }).range(end));
    at = end + 1;
  }
  for (const { from, to, kind, value } of state.field(marksField)) {
    const look = { class: `${kind} ${kind}-${value}` };
    if (!isLineMark(kind)) {
      ranges.push(Decoration.mark(look).range(from, to));
      continue;
    }
    for (let line = state.doc.lineAt(from); ; line = state.doc.line(line.number + 1)) {
      ranges.push(Decoration.line(look).range(line.from));
      if (line.to + 1 >= to) break;
    }
  }
  return Decoration.set(ranges, true);
}

function apply(view: EditorView, edit: TextEdit | null): boolean {
  if (!edit) return false;
  const { start, end, insert, caret } = edit;
  view.dispatch({
    changes: { from: start, to: end, insert },
    selection: { anchor: caret },
    annotations: isolateHistory.of("full"),
    scrollIntoView: true,
    userEvent: "input",
  });
  return true;
}

/** Tick, untick or start a task on the line of the caret. */
export function toggleTask(view: EditorView): boolean {
  return apply(view, toggleLine(view.state.doc.toString(), view.state.selection.main.from));
}

/** Tick or untick the box at `position`; caret and scroll position stay. */
function clickBox(view: EditorView, position: number) {
  const { start, end, insert } = toggleLine(view.state.doc.toString(), position);
  view.dispatch({ changes: { from: start, to: end, insert }, annotations: isolateHistory.of("full"), userEvent: "input" });
}

/** What the toolbar formats: whole lines for a heading or spacing. */
export function target(state: EditorState, kind: MarkKind): { from: number; to: number } {
  let { from, to } = state.selection.main;
  if (from === to && !isLineMark(kind)) return state.wordAt(from) ?? { from, to };
  if (!isLineMark(kind)) return { from, to };
  // A selection that ends before the first letter of a line leaves it out.
  if (to > from && state.doc.lineAt(to).from === to) to -= 1;
  return { from: state.doc.lineAt(from).from, to: state.doc.lineAt(to).to };
}

/** Give the selection a look, or take it away with null. */
export function format(view: EditorView, kind: MarkKind, value: string | null) {
  const { from, to } = target(view.state, kind);
  view.dispatch({
    effects: setMarks.of(setMark(view.state.field(marksField), from, to, kind, value)),
    annotations: isolateHistory.of("full"),
  });
}

/** Tab at the end of a sum writes the shown result into the note. */
function takeResult(view: EditorView, locale: string): boolean {
  const { head, empty } = view.state.selection.main;
  const line = view.state.doc.lineAt(head);
  const result = empty && head === line.to && readLines(line.text, locale)[0].result;
  if (!result) return false;
  const insert = ` ${result}`;
  return apply(view, { start: head, end: head, insert, caret: head + insert.length });
}

function newline(view: EditorView): boolean {
  const { head, empty } = view.state.selection.main;
  return (empty && apply(view, enter(view.state.doc.toString(), head))) || insertNewline(view);
}

const theme = EditorView.theme({
  "&": { height: "100%", color: "var(--ink)", backgroundColor: "transparent" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": {
    fontFamily: 'var(--font, "Segoe UI Variable Text"), "Segoe UI", "Segoe UI Symbol", sans-serif',
    fontSize: "var(--size)",
    lineHeight: "var(--line)",
  },
  ".cm-content": { padding: "0.5rem 0", caretColor: "var(--ink)", tabSize: "2" },
  ".cm-line": { padding: "0 0.875rem" },
  ".cm-content ::selection, .cm-line::selection": { backgroundColor: "color-mix(in srgb, var(--ink) 25%, transparent)" },
  // Out of the line, or the caret would be as tall as all of the hint.
  ".cm-placeholder": { color: "color-mix(in srgb, var(--ink) 65%, transparent)", whiteSpace: "pre-wrap", position: "absolute" },
  ".box": { cursor: "pointer" },
  ".done": { textDecoration: "line-through", opacity: "0.6" },
  ".result": { paddingLeft: "0.3em", fontWeight: "700", opacity: "0.75" },
  ".bold": { fontWeight: "700" },
  ".heading": { fontSize: "1.4em", fontWeight: "700", lineHeight: "1.3" },
  ".highlight": { borderRadius: "0.2em", boxDecorationBreak: "clone" },
  ".spacing-tight": { lineHeight: "calc(var(--line) * 0.8)" },
  ".spacing-wide": { lineHeight: "calc(var(--line) * 1.35)" },
  ".spacing-wider": { lineHeight: "calc(var(--line) * 1.75)" },
  ...Object.fromEntries(["red", "orange", "green", "blue", "purple"].map((name) => [`.ink-${name}`, { color: `var(--ink-${name})` }])),
  ...Object.fromEntries(
    ["yellow", "orange", "green", "blue", "pink"].map((name) => [`.highlight-${name}`, { backgroundColor: `var(--highlight-${name})` }]),
  ),
});

interface Options {
  parent: HTMLElement;
  text: string;
  marks: readonly Mark[];
  locale: string;
  label: string;
  hint: string;
  onchange: (text: string, marks: Mark[]) => void;
  /** The selection, its formatting or its place on screen may have changed. */
  onselect: () => void;
  onbold: () => void;
}

export function createEditor({ parent, text, marks, locale, label, hint, onchange, onselect, onbold }: Options): EditorView {
  const doc = EditorState.create({ doc: text }).doc;
  // A mark outside the text would stop the editor from starting at all.
  const kept = marks.filter(({ from, to }) => from < to && to <= doc.length);
  return new EditorView({
    parent,
    state: EditorState.create({
      doc,
      extensions: [
        marksField.init(() => kept),
        undoMarks,
        history(),
        keymap.of([
          { key: "Mod-b", run: () => (onbold(), true) },
          { key: "Mod-Enter", run: (view) => toggleTask(view) },
          { key: "Enter", run: newline, shift: insertNewline },
          { key: "Tab", run: (view) => takeResult(view, locale) },
          ...historyKeymap,
          ...standardKeymap,
        ]),
        EditorState.changeFilter.of((tr) => tr.newDoc.length <= Math.max(MAX_TEXT, tr.startState.doc.length)),
        // Of a paste that is too long, as much as fits, never half a character.
        EditorView.clipboardInputFilter.of((pasted, state) => {
          const { from, to } = state.selection.main;
          const room = Math.max(0, MAX_TEXT - state.doc.length + to - from);
          return pasted.length <= room ? pasted : pasted.slice(0, room).replace(/[\ud800-\udbff]$/, "");
        }),
        EditorView.lineWrapping,
        EditorView.contentAttributes.of({ "aria-label": label, spellcheck: "true" }),
        placeholder(hint),
        theme,
        EditorView.decorations.compute(["doc", marksField], (state) => decorate(state, locale)),
        EditorView.inputHandler.of((view, _from, _to, typed, insert) => {
          if (typed !== " ") return false;
          const space = insert();
          const box = typedBox(space.newDoc.toString(), space.newSelection.main.head);
          if (!box) return false;
          view.dispatch(space);
          return apply(view, box);
        }),
        EditorView.domEventHandlers({
          mousedown(event, view) {
            const box = event.button === 0 && event.target instanceof Element && event.target.closest(".box");
            if (!box) return false;
            clickBox(view, view.posAtDOM(box));
            return true;
          },
          // Without a selection these would take the whole line.
          copy: (_, view) => view.state.selection.main.empty,
          cut: (_, view) => view.state.selection.main.empty,
          scroll: () => onselect(),
        }),
        EditorView.updateListener.of((update) => {
          const { state, startState, docChanged } = update;
          const formatted = state.field(marksField) !== startState.field(marksField);
          if (docChanged || formatted) onchange(state.doc.toString(), state.field(marksField));
          if (docChanged || formatted || update.selectionSet || update.geometryChanged) onselect();
        }),
      ],
    }),
  });
}
