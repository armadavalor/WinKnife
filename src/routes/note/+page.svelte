<!--
  One sticky note, alone in its own small window (`modules/notes/window.rs`).
  At rest it shows only the note; its buttons come with the pointer or the focus.
-->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";

  import { noteApps, noteClose, noteEdit, noteGet, noteImage, noteNew, noteSettings, noteStyle, noteTrash, onNoteChanged, onNoteClose, onNoteStyled } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import NoteEditor from "$lib/components/note/NoteEditor.svelte";
  import { t } from "$lib/i18n";
  import { colorsOf, DEFAULT_STYLE, PAPERS, progress, readLines, type Mark, type Paper } from "$lib/notes";
  import { LOCALE_KEY, locale } from "$lib/stores/locale.svelte";
  import type { NoteContent, NoteLayer, NoteStyle } from "$lib/types";

  const LAYERS: readonly NoteLayer[] = ["normal", "top", "desktop"];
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
  /** Whether a time of the user's own is being entered. */
  let picking = $state(false);
  let editor = $state<NoteEditor>();

  const colors = $derived(colorsOf({ paper: note?.paper ?? "straw", style }));
  const lines = $derived(readLines(note?.text ?? "", locale.current));
  const tasks = $derived(progress(lines));
  const title = $derived(
    lines.map((line) => line.text.replace(/^\s*[☐☑]\s?/, "").trim()).find((line) => line !== "") ?? t("notes.empty"),
  );
  const reminder = $derived(note?.remindAt ? when(note.remindAt) : null);
  const reminderChoice = $derived(picking ? "pick" : reminder ? "set" : "");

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

  function write(text: string, marks: Mark[]) {
    if (!note) return;
    Object.assign(note, { text, marks });
    void save(SAVE_DELAY);
  }

  function onshortcut(event: KeyboardEvent) {
    if (event.key === "Escape") {
      if (menu) {
        menu = false;
        editor?.focus();
      } else editor?.escape();
    }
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
    picking = past = false;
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

  /** The list shows the time that is set, whatever was picked to set it. */
  async function pickReminder(list: HTMLSelectElement) {
    const { value } = list;
    picking = value === "pick";
    past = false;
    if (value === "") set({ remindAt: null });
    else if (value === "tomorrow") remindTomorrow();
    else if (value !== "set" && value !== "pick") remindIn(Number(value));
    await tick();
    list.value = reminderChoice;
  }

  function place(value: string) {
    if (value.startsWith("app:")) set({ app: value.slice(4) });
    else set({ layer: value as NoteLayer, app: null });
  }

  /** On leaving the field: while it is typed, half a date is a date too. */
  function remindAt(value: string) {
    const time = new Date(value).getTime();
    if (!note || !Number.isFinite(time) || (note.remindAt && value === localInput(note.remindAt))) return;
    past = time <= Date.now();
    if (past) return;
    picking = false;
    set({ remindAt: time, due: false });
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
      .then(({ text, marks, paper, layer, folded, remindAt, due, app, style: look, image }) => {
        note = { text, marks, paper, layer, folded, remindAt, due, app };
        void wear(look, image);
        unfoldDue();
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
    "rounded-md border border-[color-mix(in_srgb,var(--ink)_30%,transparent)] px-2 py-1 text-xs font-medium outline-none hover:bg-[color-mix(in_srgb,var(--ink)_12%,transparent)] focus-visible:outline-2 focus-visible:outline-[var(--ink)]";
  /** Out of the way until the note is used. */
  const quiet = "opacity-0 transition-opacity group-hover:opacity-100 group-focus-within:opacity-100";
  const list =
    "min-w-0 flex-1 rounded-md border border-[color-mix(in_srgb,var(--ink)_30%,transparent)] bg-[var(--paper)] px-1.5 py-1 outline-none focus-visible:outline-2 focus-visible:outline-[var(--ink)]";
  const item =
    "flex w-full items-center gap-2 rounded-md px-1.5 py-1.5 text-left font-medium outline-none hover:bg-[color-mix(in_srgb,var(--ink)_12%,transparent)] focus-visible:outline-2 focus-visible:outline-[var(--ink)]";
</script>

<svelte:window
  onkeydown={onshortcut}
  onpointerdown={(event) => {
    if (menu && !(event.target as Element).closest("[data-menu]")) menu = false;
  }}
/>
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
    <button type="button" class="{button} {quiet}" aria-label={t("notes.new")} title="{t('notes.new')} (Ctrl+N)" onclick={() => void noteNew().catch(() => (failed = true))}>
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
        <span class="ml-auto flex min-w-0 items-center gap-1 opacity-80" title="{t('notes.reminder')}: {reminder}">
          <Icon name="bell" class="size-3 shrink-0" /><span class="truncate">{reminder}</span>
        </span>
      {/if}
    </div>
    <button type="button" class="{button} {quiet}" aria-label={t("notes.look")} title={t("notes.look")} onclick={() => void noteSettings().catch(() => (failed = true))}>
      <Icon name="settings" class="size-4" />
    </button>
    <button type="button" class="{button} {quiet}" data-menu aria-label={t("notes.options")} title={t("notes.options")} aria-expanded={menu} onclick={() => void openMenu()}>
      <Icon name="ellipsis" class="size-4" />
    </button>
    <button type="button" class="{button} {quiet}" aria-label={t("notes.close")} title={t("notes.closeHint")} onclick={() => void leave(noteClose)}>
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

    <!-- Before the text, so that Tab leads from the button into the menu. -->
    {#if menu}
      <div
        data-menu
        class="absolute right-2 top-9 z-20 flex max-h-[calc(100%-2.75rem)] w-60 max-w-[calc(100%-1rem)] flex-col gap-2 overflow-y-auto rounded-lg border border-[color-mix(in_srgb,var(--ink)_25%,transparent)] bg-[var(--paper)] p-2 text-xs shadow-lg"
      >
        <div class="flex justify-between px-1.5 py-1" role="group" aria-label={t("notes.paper")}>
          {#each Object.entries(PAPERS) as [paper, look] (paper)}
            <button
              type="button"
              class="size-5 rounded-full border-2 outline-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--ink)]"
              style:background={look.paper}
              style:border-color={note.paper === paper && !style.color ? "var(--ink)" : "color-mix(in srgb, var(--ink) 25%, transparent)"}
              aria-label={t(`notes.paper.${paper as Paper}`)}
              title={t(`notes.paper.${paper as Paper}`)}
              aria-pressed={note.paper === paper && !style.color}
              onclick={() => setPaper(paper as Paper)}
            ></button>
          {/each}
        </div>

        <label class="flex items-center gap-2 pl-1.5" title={t("notes.reminder")}>
          <Icon name="bell" class="size-4 shrink-0" />
          <select class={list} aria-label={t("notes.reminder")} value={reminderChoice} onchange={(event) => void pickReminder(event.currentTarget)}>
            <option value="">{t("notes.reminderNone")}</option>
            {#if reminder}<option value="set">{reminder}</option>{/if}
            <option value="10">{t("notes.in10")}</option>
            <option value="60">{t("notes.in60")}</option>
            <option value="tomorrow">{t("notes.tomorrow")}</option>
            <option value="pick">{t("notes.reminderPick")}</option>
          </select>
        </label>
        {#if picking}
          <input
            type="datetime-local"
            class="{list} ml-7.5"
            aria-label={t("notes.reminderTime")}
            min={localInput(Date.now())}
            value={note.remindAt ? localInput(note.remindAt) : ""}
            onblur={(event) => remindAt(event.currentTarget.value)}
            onkeydown={(event) => event.key === "Enter" && remindAt(event.currentTarget.value)}
          />
          {#if past}<p role="alert" class="ml-7.5 font-semibold">{t("notes.past")}</p>{/if}
        {/if}

        <label class="flex items-center gap-2 pl-1.5" title={t("notes.layer")}>
          <Icon name="app-window" class="size-4 shrink-0" />
          <select class={list} aria-label={t("notes.layer")} value={note.app ? `app:${note.app}` : note.layer} onchange={(event) => place(event.currentTarget.value)}>
            {#each LAYERS as layer (layer)}<option value={layer}>{t(`notes.layer.${layer}`)}</option>{/each}
            <optgroup label={t("notes.app")}>
              {#if note.app && !apps.includes(note.app)}<option value="app:{note.app}">{note.app}</option>{/if}
              {#each apps as app (app)}<option value="app:{app}">{app}</option>{/each}
            </optgroup>
          </select>
        </label>

        <div class="border-t border-[color-mix(in_srgb,var(--ink)_20%,transparent)] pt-1">
          <button type="button" class={item} onclick={fold}><Icon name="minus" class="size-4" />{t("notes.fold")}</button>
          <button type="button" class={item} onclick={() => void leave(noteTrash)}><Icon name="trash" class="size-4" />{t("notes.trash")}</button>
        </div>
      </div>
    {/if}

    <NoteEditor
      bind:this={editor}
      text={note.text}
      marks={note.marks}
      {style}
      dark={colors.dark}
      onchange={write}
    />
    <footer class="flex h-8 shrink-0 items-center px-1 {quiet}">
      <button type="button" class={button} aria-label={t("notes.task")} title="{t('notes.task')} (Ctrl+Enter)" onclick={() => editor?.task()}>
        <Icon name="list-checks" class="size-4" />
      </button>
    </footer>
  {:else if failed}
    <p role="alert" class="px-3 text-xs font-semibold">{t("notes.notSaved")}</p>
  {/if}
</div>

<style>
  /* The window is transparent; the note paints its own background. */
  :global(html body) {
    background: transparent;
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
