<!--
  One sticky note, alone in its own small window (`modules/notes/window.rs`).

  The text is a plain textarea with transparent letters over a styled copy of
  itself: the copy strikes done tasks and shows results, the textarea keeps
  undo, spell checking and input methods native. Both must therefore lay out
  exactly alike, so the copy changes colours only, never sizes or weights.
-->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";

  import { noteApps, noteClose, noteEdit, noteGet, noteImage, noteNew, noteSettings, noteStyle, noteTrash, onNoteChanged, onNoteClose, onNoteStyled } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import { t } from "$lib/i18n";
  import { boxAt, colorsOf, DEFAULT_STYLE, enter, PAPERS, progress, readLines, toggleLine, typedBox, type Paper, type TextEdit } from "$lib/notes";
  import { LOCALE_KEY, locale } from "$lib/stores/locale.svelte";
  import type { NoteContent, NoteLayer, NoteStyle } from "$lib/types";

  const LAYERS: readonly NoteLayer[] = ["normal", "top", "desktop"];
  /** Mirrored in `modules/notes.rs`. */
  const MAX_TEXT = 60_000;
  const SAVE_DELAY = 400;

  let note = $state<NoteContent | null>(null);
  let style = $state<NoteStyle>(DEFAULT_STYLE);
  /** Object URL of the background picture. */
  let picture = $state<string | null>(null);
  let pictureTime: number | null = null;
  let menu = $state(false);
  let apps = $state<string[]>([]);
  let failed = $state(false);
  let past = $state(false);
  let editor = $state<HTMLTextAreaElement>();

  const colors = $derived(colorsOf({ paper: note?.paper ?? "straw", style }));
  const lines = $derived(readLines(note?.text ?? "", locale.current));
  const tasks = $derived(progress(lines));
  const title = $derived(
    lines.map((line) => line.text.replace(/^\s*[☐☑]\s?/, "").trim()).find((line) => line !== "") ?? t("notes.empty"),
  );
  const reminder = $derived(note?.remindAt ? when(note.remindAt) : null);

  function when(time: number): string {
    const date = new Date(time);
    const today = date.toDateString() === new Date().toDateString();
    return date.toLocaleString(locale.current, today ? { timeStyle: "short" } : { dateStyle: "short", timeStyle: "short" });
  }

  /* Saving: one request at a time, always with the newest state. */
  let timer: ReturnType<typeof setTimeout> | undefined;
  let saving: Promise<void> = Promise.resolve();

  /** With a delay, at most one save per delay, also during steady typing. */
  function save(delay = 0): Promise<void> {
    if (delay > 0) {
      timer ??= setTimeout(() => void save(), delay);
      return saving;
    }
    clearTimeout(timer);
    timer = undefined;
    saving = saving.then(async () => {
      if (!note) return;
      try {
        await noteEdit($state.snapshot(note));
        failed = false;
      } catch {
        failed = true;
      }
    });
    return saving;
  }

  function set(change: Partial<NoteContent>) {
    if (!note) return;
    Object.assign(note, change);
    void save();
  }

  /** A paper is a background with its text colour, so it replaces both. */
  function setPaper(paper: Paper) {
    set({ paper });
    if (!style.color && !style.ink) return;
    style = { ...style, color: null, ink: null };
    void noteStyle($state.snapshot(style)).catch(() => (failed = true));
  }

  /** Take over a look; the picture is only read again when it changed. */
  async function wear(look: NoteStyle, time: number | null) {
    style = look;
    if (time === pictureTime) return;
    pictureTime = time;
    const data = time && (await noteImage().catch(() => null));
    if (time !== pictureTime) return;
    if (picture) URL.revokeObjectURL(picture);
    picture = data
      ? URL.createObjectURL(new Blob([Uint8Array.from(atob(data), (char) => char.charCodeAt(0))], { type: "image/webp" }))
      : null;
  }

  /** Through `insertText`, so Ctrl+Z takes it back like typing. */
  function apply(edit: TextEdit | null): boolean {
    if (!edit || !editor) return false;
    editor.focus();
    editor.setSelectionRange(edit.start, edit.end);
    if (edit.insert) document.execCommand("insertText", false, edit.insert);
    else if (edit.end > edit.start) document.execCommand("delete");
    editor.setSelectionRange(edit.caret, edit.caret);
    return true;
  }

  function oninput(event: Event) {
    void save(SAVE_DELAY);
    if (event instanceof InputEvent && event.data === " " && editor) {
      apply(typedBox(editor.value, editor.selectionStart));
    }
  }

  function onclick() {
    if (!editor || editor.selectionStart !== editor.selectionEnd) return;
    if (boxAt(editor.value, editor.selectionStart)) apply(toggleLine(editor.value, editor.selectionStart));
  }

  function onkeydown(event: KeyboardEvent) {
    if (!editor || event.isComposing) return;
    const { value, selectionStart: at, selectionEnd } = editor;
    if (event.key === "Enter" && event.ctrlKey) {
      event.preventDefault();
      apply(toggleLine(value, at));
    } else if (event.key === "Enter" && !event.shiftKey && at === selectionEnd) {
      if (apply(enter(value, at))) event.preventDefault();
    } else if (event.key === "Tab" && at === selectionEnd && !event.shiftKey) {
      // Tab writes the shown result into the note.
      const line = value.slice(0, at).split("\n").length - 1;
      const result = lines[line]?.result;
      if (result && (value[at] ?? "\n") === "\n") {
        event.preventDefault();
        const insert = ` ${result}`;
        apply({ start: at, end: at, insert, caret: at + insert.length });
      }
    }
  }

  function onshortcut(event: KeyboardEvent) {
    if (event.key === "Escape" && menu) menu = false;
    if (event.ctrlKey && !event.altKey && event.key.toLowerCase() === "n") {
      event.preventDefault();
      void noteNew().catch(() => (failed = true));
    }
  }

  /** The header moves the window; a double click rolls the note up or down. */
  function ongrab(event: MouseEvent) {
    if (event.button !== 0) return;
    if (event.detail === 2) fold();
    else void getCurrentWindow().startDragging();
  }

  /** A reminder needs its buttons in view. */
  function unfoldDue() {
    if (note?.due && note.folded) set({ folded: false });
  }

  function fold() {
    if (!note) return;
    menu = false;
    set({ folded: !note.folded });
  }

  async function openMenu() {
    menu = !menu;
    if (!menu) return;
    if (note?.folded) set({ folded: false });
    apps = await noteApps().catch(() => []);
  }

  function remindIn(minutes: number) {
    set({ remindAt: Date.now() + minutes * 60_000, due: false });
  }

  function remindTomorrow() {
    const time = new Date();
    time.setDate(time.getDate() + 1);
    time.setHours(9, 0, 0, 0);
    set({ remindAt: time.getTime(), due: false });
  }

  /** On leaving the field: while it is typed, half a date is a date too. */
  function remindAt(value: string) {
    const time = new Date(value).getTime();
    if (!note || !Number.isFinite(time) || (note.remindAt && value === localInput(note.remindAt))) return;
    past = time <= Date.now();
    if (!past) set({ remindAt: time, due: false });
  }

  /** What `datetime-local` wants: local time without a zone. */
  function localInput(time: number): string {
    const date = new Date(time);
    return new Date(time - date.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
  }

  async function leave(action: () => Promise<void>) {
    await save();
    // Nothing typed may be lost to a failed save.
    if (!note || !failed) await action().catch(() => (failed = true));
  }

  onMount(() => {
    void noteGet()
      .then(async ({ text, paper, layer, folded, remindAt, due, app, style: look, image }) => {
        note = { text, paper, layer, folded, remindAt, due, app };
        void wear(look, image);
        unfoldDue();
        await tick();
        if (document.hasFocus()) editor?.focus();
      })
      .catch(() => (failed = true));
    // Only a reminder changes a note from outside; the text here is newer.
    const listening = onNoteChanged((changed) => {
      if (!note) return;
      Object.assign(note, { remindAt: changed.remindAt, due: changed.due });
      menu = false;
      unfoldDue();
    });
    const styling = onNoteStyled((changed) => void wear(changed.style, changed.image));
    const closing = onNoteClose(() => void leave(noteClose));
    const flush = () => void save();
    // The language is chosen in the main window; labels and numbers follow it.
    const relabel = (event: StorageEvent) => {
      if (event.key === LOCALE_KEY) void save().then(() => failed || location.reload());
    };
    window.addEventListener("blur", flush);
    window.addEventListener("storage", relabel);
    return () => {
      window.removeEventListener("blur", flush);
      window.removeEventListener("storage", relabel);
      void listening.then((stop) => stop());
      void styling.then((stop) => stop());
      void closing.then((stop) => stop());
    };
  });

  const button =
    "grid size-7 shrink-0 place-items-center rounded-md outline-none hover:bg-[color-mix(in_srgb,var(--ink)_14%,transparent)] focus-visible:outline-2 focus-visible:outline-[var(--ink)]";
  const chip =
    "rounded-md border border-[color-mix(in_srgb,var(--ink)_30%,transparent)] px-2 py-1 text-xs font-medium outline-none hover:bg-[color-mix(in_srgb,var(--ink)_12%,transparent)] focus-visible:outline-2 focus-visible:outline-[var(--ink)] aria-pressed:bg-[var(--ink)] aria-pressed:text-[var(--paper)]";
</script>

<svelte:window onkeydown={onshortcut} />
<svelte:head><title>{title}</title></svelte:head>

<div
  class="note group relative isolate flex h-screen flex-col overflow-hidden text-[var(--ink)]"
  class:due={note?.due}
  style:--paper={colors.paper}
  style:--ink={colors.ink}
  style:color-scheme={colors.dark ? "dark" : "light"}
>
  <!-- Its own layer, so the text stays solid while the background is not. -->
  <div
    class="absolute inset-0 -z-10 bg-[var(--paper)] bg-cover bg-center"
    style:opacity={style.opacity / 100}
    style:background-image={picture && `url("${picture}")`}
    aria-hidden="true"
  ></div>
  <header class="flex h-9 shrink-0 select-none items-center gap-0.5 px-1">
    <button type="button" class={button} aria-label={t("notes.new")} title="{t('notes.new')} (Ctrl+N)" onclick={() => void noteNew().catch(() => (failed = true))}>
      <Icon name="plus" class="size-4" />
    </button>
    <!-- Folding by keyboard is in the menu. -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="flex h-full min-w-0 flex-1 cursor-grab items-center gap-2 px-1 text-xs font-medium" onmousedown={ongrab}>
      {#if note?.folded}
        <span class="truncate">{title}</span>
      {/if}
      {#if tasks}
        <span class="shrink-0 tabular-nums opacity-80" aria-label={t("notes.progress", { ...tasks })}>{tasks.done}/{tasks.total}</span>
      {/if}
      {#if reminder}
        <span class="ml-auto flex shrink-0 items-center gap-1 opacity-80" title={t("notes.reminder")}>
          <Icon name="bell" class="size-3" />{reminder}
        </span>
      {/if}
    </div>
    <button type="button" class={button} aria-label={t("notes.options")} title={t("notes.options")} aria-expanded={menu} onclick={() => void openMenu()}>
      <Icon name="ellipsis" class="size-4" />
    </button>
    <button type="button" class={button} aria-label={t("notes.close")} title={t("notes.closeHint")} onclick={() => void leave(noteClose)}>
      <Icon name="x" class="size-4" />
    </button>
  </header>

  {#if note && !note.folded}
    {#if tasks}
      <div class="mx-3 h-0.5 shrink-0 rounded bg-[color-mix(in_srgb,var(--ink)_15%,transparent)]" aria-hidden="true">
        <div class="h-full origin-left rounded bg-[var(--ink)] transition-transform" style:transform="scaleX({tasks.done / tasks.total})"></div>
      </div>
    {/if}

    {#if note.due}
      <div role="alert" class="mx-2 mt-2 flex shrink-0 flex-wrap items-center gap-1.5 rounded-lg bg-[color-mix(in_srgb,var(--ink)_12%,transparent)] px-2 py-1.5 text-xs">
        <span class="flex min-w-0 flex-1 items-center gap-1.5 font-semibold"><Icon name="bell" class="size-3.5" />{t("notes.due")}</span>
        <button type="button" class={chip} onclick={() => remindIn(10)}>{t("notes.snooze")}</button>
        <button type="button" class={chip} onclick={() => set({ due: false })}>{t("notes.dismiss")}</button>
      </div>
    {/if}
    {#if failed}
      <p role="alert" class="mx-3 mt-2 shrink-0 text-xs font-semibold">{t("notes.notSaved")}</p>
    {/if}

    {#if menu}
      <div class="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto bg-[var(--paper)] px-3 py-2 text-xs">
        <div class="flex gap-1.5" role="group" aria-label={t("notes.paper")}>
          {#each Object.entries(PAPERS) as [paper, look] (paper)}
            <button
              type="button"
              class="size-6 rounded-full border-2 outline-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--ink)]"
              style:background={look.paper}
              style:border-color={note.paper === paper && !style.color ? "var(--ink)" : "color-mix(in srgb, var(--ink) 25%, transparent)"}
              aria-label={t(`notes.paper.${paper as Paper}`)}
              aria-pressed={note.paper === paper && !style.color}
              onclick={() => setPaper(paper as Paper)}
            ></button>
          {/each}
        </div>
        <button type="button" class="{chip} self-start" onclick={() => { menu = false; void noteSettings().catch(() => (failed = true)); }}>
          {t("notes.look")}…
        </button>

        <div class="flex flex-col gap-1.5" role="group" aria-label={t("notes.reminder")}>
          <span class="font-semibold">{t("notes.reminder")}</span>
          <div class="flex flex-wrap gap-1.5">
            <button type="button" class={chip} onclick={() => remindIn(10)}>{t("notes.in10")}</button>
            <button type="button" class={chip} onclick={() => remindIn(60)}>{t("notes.in60")}</button>
            <button type="button" class={chip} onclick={remindTomorrow}>{t("notes.tomorrow")}</button>
          </div>
          <div class="flex items-center gap-1.5">
            <input
              type="datetime-local"
              class="min-w-0 flex-1 rounded-md border border-[color-mix(in_srgb,var(--ink)_30%,transparent)] bg-transparent px-2 py-1"
              aria-label={t("notes.reminderTime")}
              min={localInput(Date.now())}
              value={note.remindAt ? localInput(note.remindAt) : ""}
              onblur={(event) => remindAt(event.currentTarget.value)}
              onkeydown={(event) => event.key === "Enter" && remindAt(event.currentTarget.value)}
            />
            {#if note.remindAt}
              <button type="button" class={button} aria-label={t("notes.reminderClear")} onclick={() => set({ remindAt: null })}>
                <Icon name="x" class="size-3.5" />
              </button>
            {/if}
          </div>
          {#if past}<p role="alert" class="font-semibold">{t("notes.past")}</p>{/if}
        </div>

        <div class="flex flex-col gap-1.5" role="group" aria-label={t("notes.layer")}>
          <span class="font-semibold">{t("notes.layer")}</span>
          <div class="flex flex-wrap gap-1.5">
            {#each LAYERS as layer (layer)}
              <button type="button" class={chip} aria-pressed={!note.app && note.layer === layer} onclick={() => set({ layer, app: null })}>
                {t(`notes.layer.${layer}`)}
              </button>
            {/each}
          </div>
          <label class="flex flex-col gap-1">
            {t("notes.app")}
            <select
              class="rounded-md border border-[color-mix(in_srgb,var(--ink)_30%,transparent)] bg-[var(--paper)] px-2 py-1"
              value={note.app ?? ""}
              onchange={(event) => set({ app: event.currentTarget.value || null })}
            >
              <option value="">{t("notes.appNone")}</option>
              {#if note.app && !apps.includes(note.app)}<option value={note.app}>{note.app}</option>{/if}
              {#each apps as app (app)}<option value={app}>{app}</option>{/each}
            </select>
          </label>
        </div>

        <div class="mt-auto flex gap-1.5 border-t border-[color-mix(in_srgb,var(--ink)_20%,transparent)] pt-2">
          <button type="button" class={chip} onclick={fold}>{t("notes.fold")}</button>
          <button type="button" class="{chip} ml-auto" onclick={() => void leave(noteTrash)}>{t("notes.trash")}</button>
        </div>
      </div>
    {:else}
      <!-- The copy sets the height; the textarea fills it and never scrolls itself. -->
      <div
        class="min-h-0 flex-1 overflow-y-auto"
        style:--font={style.font && `"${style.font}"`}
        style:--size="{style.fontSize / 16}rem"
        style:--line={style.lineSpacing / 100}
      >
        <div class="relative min-h-full">
          <div class="page pointer-events-none" aria-hidden="true">{#each lines as line, index (index)}{line.text.slice(0, line.box)}<span class:done={line.done}>{line.text.slice(line.box)}</span>{#if line.result}<span class="result">{line.result}</span>{/if}{index < lines.length - 1 ? "\n" : "\u200b"}{/each}</div>
          <textarea
            bind:this={editor}
            bind:value={note.text}
            class="page absolute inset-0 size-full resize-none overflow-hidden bg-transparent text-transparent caret-[var(--ink)] outline-none placeholder:text-[color-mix(in_srgb,var(--ink)_65%,transparent)] selection:bg-[color-mix(in_srgb,var(--ink)_25%,transparent)] selection:text-transparent"
            aria-label={t("notes.text")}
            placeholder={t("notes.placeholder")}
            maxlength={MAX_TEXT}
            {oninput}
            {onclick}
            {onkeydown}
          ></textarea>
        </div>
      </div>
      <footer class="flex h-8 shrink-0 items-center px-1 opacity-0 transition-opacity focus-within:opacity-100 group-hover:opacity-100">
        <button
          type="button"
          class={button}
          aria-label={t("notes.task")}
          title="{t('notes.task')} (Ctrl+Enter)"
          onclick={() => editor && apply(toggleLine(editor.value, editor.selectionStart))}
        >
          <Icon name="list-checks" class="size-4" />
        </button>
      </footer>
    {/if}
  {:else if failed}
    <p role="alert" class="px-3 text-xs font-semibold">{t("notes.notSaved")}</p>
  {/if}
</div>

<style>
  /* The window is transparent; the note paints its own background. */
  :global(html body) {
    background: transparent;
  }
  .page {
    padding: 0.5rem 0.875rem;
    font: 400 var(--size) / var(--line) var(--font, "Segoe UI Variable Text"), "Segoe UI", "Segoe UI Symbol", sans-serif;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    tab-size: 2;
    letter-spacing: normal;
  }
  .done {
    text-decoration: line-through;
    opacity: 0.6;
  }
  /* Takes no room, so the lines below stay under the caret. */
  .result {
    display: inline-block;
    width: 0;
    padding-left: 0.3em;
    margin-right: -0.3em;
    overflow: visible;
    white-space: nowrap;
    line-height: 1;
    font-weight: 700;
    opacity: 0.75;
  }
  @media (prefers-reduced-motion: no-preference) {
    .due {
      animation: due 1.2s ease-in-out 5;
    }
  }
  @keyframes due {
    50% {
      box-shadow: inset 0 0 0 4px var(--ink);
    }
  }
</style>
