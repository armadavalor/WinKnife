<!--
  Sticky notes as one card: every note as a small sheet of its own paper, with
  search and the trash. Writing happens in a note's own window.
  Used by /notes and by /desktop.
-->
<script lang="ts">
  import { onMount } from "svelte";

  import { deleteNote, listNotes, noteNew, notesMenuGet, notesMenuSet, onNotesChanged, openNote, restoreNote, trashNote } from "$lib/api";
  import ConfirmDialog from "$lib/components/ConfirmDialog.svelte";
  import EmptyState from "$lib/components/EmptyState.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import SystemSwitch from "$lib/components/SystemSwitch.svelte";
  import { formatDateTime } from "$lib/format";
  import { t } from "$lib/i18n";
  import { colorsOf, progress, readLines } from "$lib/notes";
  import { locale } from "$lib/stores/locale.svelte";
  import { fold } from "$lib/toolSearch";
  import type { Note } from "$lib/types";

  let notes = $state<Note[] | null>(null);
  let failed = $state(false);
  let query = $state("");
  let showTrash = $state(false);
  let deleting = $state<Note | null>(null);

  const kept = $derived((notes ?? []).filter((note) => note.trashedAt === null));
  const trashed = $derived((notes ?? []).filter((note) => note.trashedAt !== null));
  const shown = $derived(kept.filter((note) => fold(note.text).includes(fold(query.trim()))));

  /** Changes can arrive faster than the list: one request, then the newest. */
  let loading = false;
  let stale = false;
  async function refresh() {
    stale = true;
    if (loading) return;
    loading = true;
    try {
      while (stale) {
        stale = false;
        notes = await listNotes();
      }
      failed = false;
    } catch {
      failed = true;
    } finally {
      loading = false;
    }
  }

  async function run(action: Promise<void>) {
    try {
      await action;
      await refresh();
    } catch {
      failed = true;
    }
  }

  /** The first lines, or a word for a note with nothing in it yet. */
  function excerpt(note: Note): string {
    return note.text.trim().split("\n").slice(0, 7).join("\n").slice(0, 400) || t("notes.empty");
  }

  onMount(() => {
    void refresh();
    const listening = onNotesChanged(() => void refresh());
    return () => void listening.then((stop) => stop());
  });

  const sheet = "flex flex-col rounded-xl shadow-sm";
  const tool =
    "grid size-7 place-items-center rounded-md outline-none hover:bg-black/10 focus-visible:outline-2 focus-visible:outline-current";
</script>

<section
  id="notes"
  aria-labelledby="notes-title"
  class="flex scroll-mt-6 flex-col gap-4 rounded-2xl border border-surface-3/60 panel p-5 shadow-sm"
>
  <header class="flex flex-wrap items-center gap-3">
    <h2 id="notes-title" class="mr-auto flex items-center gap-2.5 text-lg font-semibold text-ink">
      <Icon name="sticky-note" class="size-5 text-accent" />
      {t("module.notes.name")}
    </h2>
    {#if kept.length > 6}
      <input
        type="search"
        class="w-48 rounded-lg border border-surface-3 bg-surface-2 px-3 py-1.5 text-sm text-ink placeholder:text-ink-muted"
        aria-label={t("notes.search")}
        placeholder={t("notes.search")}
        bind:value={query}
      />
    {/if}
    <button type="button" class="btn-primary" onclick={() => void run(noteNew())}>{t("notes.new")}</button>
  </header>

  {#if failed}
    <div role="alert" class="flex flex-wrap items-center gap-3 text-sm text-risk-danger">
      <p>{t("notes.failed")}</p>
      <button type="button" class="btn-outline" onclick={() => void refresh()}>{t("desktop.retry")}</button>
    </div>
  {/if}

  {#if notes && kept.length === 0}
    <EmptyState message={t("notes.none")}>
      {#snippet icon()}<Icon name="sticky-note" class="size-8" />{/snippet}
    </EmptyState>
  {:else if notes && shown.length === 0}
    <p class="text-sm text-ink-muted">{t("notes.noMatch")}</p>
  {:else}
    <ul class="grid grid-cols-[repeat(auto-fill,minmax(12rem,1fr))] gap-3">
      {#each shown as note (note.id)}
        {@const colors = colorsOf(note)}
        {@const tasks = progress(readLines(note.text, locale.current))}
        <li class={sheet} style:background={colors.paper} style:color={colors.ink}>
          <button
            type="button"
            class="flex min-h-28 flex-1 items-start rounded-t-xl px-3 pt-3 text-left outline-none focus-visible:outline-2 focus-visible:outline-accent"
            onclick={() => void run(openNote(note.id))}
          >
            <span class="line-clamp-6 whitespace-pre-wrap text-sm leading-snug [overflow-wrap:anywhere] [font-family:'Segoe_UI_Variable_Text','Segoe_UI','Segoe_UI_Symbol',sans-serif]">{excerpt(note)}</span>
          </button>
          <div class="flex min-h-9 items-center gap-2 px-2 pb-1 text-xs font-medium">
            <span class="flex min-w-0 flex-1 flex-wrap gap-x-2 px-1">
              {#if tasks}<span class="tabular-nums">{t("notes.progress", { ...tasks })}</span>{/if}
              {#if note.remindAt}
                <span class="flex items-center gap-1"><Icon name="bell" class="size-3" />{formatDateTime(new Date(note.remindAt).toISOString())}</span>
              {/if}
              {#if !note.open}<span>{t("notes.closed")}</span>{/if}
            </span>
            <button type="button" class={tool} aria-label={t("notes.trash")} title={t("notes.trash")} onclick={() => void run(trashNote(note.id))}>
              <Icon name="trash" class="size-4" />
            </button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}

  {#if trashed.length > 0}
    <div class="flex flex-col gap-3 border-t border-surface-3 pt-3">
      <button type="button" class="btn-ghost self-start" aria-expanded={showTrash} onclick={() => (showTrash = !showTrash)}>
        {t("notes.trashCount", { count: trashed.length })}
      </button>
      {#if showTrash}
        <ul class="flex flex-col gap-1">
          {#each trashed as note (note.id)}
            <li class="flex items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-surface-2">
              <span class="size-3 shrink-0 rounded-full" style:background={colorsOf(note).paper} aria-hidden="true"></span>
              <span class="min-w-0 flex-1 truncate text-sm text-ink">{excerpt(note).replaceAll("\n", " · ")}</span>
              <button type="button" class="btn-outline" onclick={() => void run(restoreNote(note.id))}>{t("notes.restore")}</button>
              <button type="button" class="btn-ghost" onclick={() => (deleting = note)}>{t("notes.delete")}</button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}

  <div class="border-t border-surface-3 pt-3">
    <SystemSwitch
      id="notes-menu"
      label={t("notes.menu.label")}
      hint={t("notes.menu.hint")}
      error={t("notes.menu.error")}
      read={notesMenuGet}
      write={notesMenuSet}
    />
  </div>
</section>

<ConfirmDialog
  open={deleting !== null}
  title={t("notes.deleteTitle")}
  message={t("notes.deleteMessage")}
  detail={deleting ? excerpt(deleting) : undefined}
  confirmLabel={t("notes.delete")}
  onconfirm={() => {
    const id = deleting?.id;
    deleting = null;
    if (id) void run(deleteNote(id));
  }}
  oncancel={() => (deleting = null)}
/>
