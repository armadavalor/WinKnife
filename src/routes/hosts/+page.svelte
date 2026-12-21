<!--
  Hosts file editor (K-019).

  Every edit happens on a draft in this page (the file's lines). The list is
  grouped by comment headers, searchable and virtualized, so a 50k-line
  blocklist stays one row until opened. The backend validates and diffs the
  draft read-only; only "Save" writes, after a confirm, a backup and a UAC
  prompt. Backups are never deleted and each can be restored with one click.
-->
<script lang="ts">
  import { onMount, tick } from "svelte";

  import {
    hostsBackups,
    hostsFlushDns,
    hostsPreview,
    hostsRead,
    hostsRestore,
    hostsRevealBackup,
    hostsSave,
  } from "$lib/api";
  import ConfirmDialog from "$lib/components/ConfirmDialog.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import LoadingNote from "$lib/components/LoadingNote.svelte";
  import PageHeader from "$lib/components/PageHeader.svelte";
  import { formatCount, formatDateTime } from "$lib/format";
  import {
    buildGroups,
    flatten,
    insertEntry,
    parseAll,
    removeGroup,
    removeLines,
    replaceLine,
    setEnabled,
    stats,
    summarize,
    type ChangeSummary,
    type Filter,
    type Group,
    type ViewItem,
  } from "$lib/hosts/model";
  import { t, tReason, tModuleDescription, tModuleName } from "$lib/i18n";
  import { moduleStore } from "$lib/stores/modules.svelte";
  import {
    isApiError,
    type HostsBackup,
    type HostsDocument,
    type HostsPreview,
    type HostsSaveOutcome,
  } from "$lib/types";

  const MODULE_ID = "hosts";
  const PREVIEW_DELAY_MS = 250;
  const ROW_HEIGHT = 40;
  const OVERSCAN = 8;
  const HISTORY_LIMIT = 30;
  const DIFF_ROWS_SHOWN = 400;
  const FILTERS: readonly Filter[] = ["all", "custom", "blocked", "disabled"];

  const manifest = $derived(moduleStore.find(MODULE_ID));

  let doc = $state<HostsDocument | null>(null);
  let lines = $state.raw<string[]>([]);
  let history = $state.raw<string[][]>([]);
  let preview = $state<HostsPreview | null>(null);
  let previewText = $state<string | null>(null);
  let backups = $state<HostsBackup[]>([]);
  let query = $state("");
  let filter = $state<Filter>("all");
  let toggled = $state.raw(new Set<string>());
  let selected = $state.raw(new Set<number>());
  let editing = $state<number | null>(null);
  let editText = $state("");
  let adding = $state(false);
  let newIp = $state("");
  let newNames = $state("");
  let textOpen = $state(false);
  let diffOpen = $state(false);
  let busy = $state(false);
  let confirmSave = $state(false);
  let restoreTarget = $state<HostsBackup | null>(null);
  let outcome = $state<HostsSaveOutcome | null>(null);
  let flushing = $state(false);
  let flushOutput = $state<string | null>(null);
  let error = $state<string | null>(null);
  let scrollTop = $state(0);
  let viewHeight = $state(600);
  let listEl = $state<HTMLDivElement | null>(null);
  let backupsEl = $state<HTMLElement | null>(null);

  const readOnly = $derived(doc?.readOnly ?? null);
  const editable = $derived(doc !== null && readOnly === null && !busy);
  const original = $derived(doc ? doc.text.split("\n") : []);
  const draftText = $derived(lines.join("\n"));
  const rows = $derived(parseAll(lines));
  const groups = $derived(buildGroups(rows));
  const view = $derived(flatten(rows, groups, filter, query, toggled));
  const counts = $derived(stats(rows, groups));
  const changed = $derived(doc !== null && draftText !== doc.text);
  const summary = $derived(changed ? summarize(original, lines) : null);
  const fresh = $derived(preview !== null && previewText === draftText);
  const problems = $derived(fresh ? (preview?.problems ?? []) : []);
  const canSave = $derived(editable && changed && fresh && problems.length === 0);
  const shownItems = $derived(view.flatMap((item) => (item.type === "group" ? item.items : [])));
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN));
  const last = $derived(Math.min(view.length, Math.ceil((scrollTop + viewHeight) / ROW_HEIGHT) + OVERSCAN));
  const visible = $derived(view.slice(first, last));

  function message(err: unknown): string {
    return isApiError(err) ? err.message : String(err);
  }

  async function load(): Promise<void> {
    try {
      const [read, list] = await Promise.all([hostsRead(), hostsBackups()]);
      doc = read;
      lines = read.text.split("\n");
      history = [];
      selected = new Set();
      editing = null;
      backups = list;
    } catch (err: unknown) {
      error = message(err);
    }
  }

  onMount(() => {
    void load();
  });

  // Re-validate and re-diff the draft shortly after each edit.
  $effect(() => {
    if (doc === null) return;
    const text = draftText;
    const timer = setTimeout(() => {
      hostsPreview(text)
        .then((result) => {
          if (text === draftText) {
            preview = result;
            previewText = text;
          }
        })
        .catch((err: unknown) => {
          error = message(err);
        });
    }, PREVIEW_DELAY_MS);
    return () => clearTimeout(timer);
  });

  /** Apply an edit to the draft, keeping the previous draft for Undo. */
  function commit(next: string[], keepSelection = false): void {
    history = [...history.slice(-(HISTORY_LIMIT - 1)), lines];
    lines = next;
    editing = null;
    if (!keepSelection) selected = new Set();
  }

  function undo(): void {
    const previous = history.at(-1);
    if (!previous) return;
    history = history.slice(0, -1);
    lines = previous;
    selected = new Set();
    editing = null;
  }

  function discard(): void {
    if (doc) commit(doc.text.split("\n"));
  }

  function toggleGroup(group: Group): void {
    const next = new Set(toggled);
    if (!next.delete(group.id)) next.add(group.id);
    toggled = next;
  }

  function select(indices: number[], on: boolean): void {
    const next = new Set(selected);
    for (const index of indices) {
      if (on) next.add(index);
      else next.delete(index);
    }
    selected = next;
  }

  function allSelected(indices: number[]): boolean {
    return indices.length > 0 && indices.every((index) => selected.has(index));
  }

  function anyOn(indices: number[]): boolean {
    return indices.some((index) => {
      const row = rows[index];
      return row.kind === "entry" && row.on;
    });
  }

  function addEntry(): void {
    const entry = `${newIp.trim()} ${newNames.trim().split(/\s+/).join(" ")}`;
    commit(insertEntry(lines, groups, entry));
    newIp = "";
    newNames = "";
    adding = false;
    query = "";
    filter = "all";
  }

  function finishEdit(): void {
    if (editing === null) return;
    const index = editing;
    editing = null;
    if (editText !== lines[index]) commit(replaceLine(lines, index, editText), true);
  }

  async function startEdit(index: number): Promise<void> {
    editing = index;
    editText = lines[index];
    await tick();
    listEl?.querySelector<HTMLInputElement>("input[data-edit]")?.focus();
  }

  async function showBackups(): Promise<void> {
    await tick();
    backupsEl?.scrollIntoView({ behavior: "smooth", block: "start" });
  }

  function summaryText(s: ChangeSummary | null): string {
    if (s === null) return "";
    const parts = [
      s.added > 0 ? t("hosts.sum.added", { count: formatCount(s.added) }) : null,
      s.removed > 0 ? t("hosts.sum.removed", { count: formatCount(s.removed) }) : null,
      s.enabled > 0 ? t("hosts.sum.enabled", { count: formatCount(s.enabled) }) : null,
      s.disabled > 0 ? t("hosts.sum.disabled", { count: formatCount(s.disabled) }) : null,
    ].filter((part) => part !== null);
    return parts.length > 0 ? parts.join(", ") : t("hosts.sum.other");
  }

  function filterCount(id: Filter): number {
    switch (id) {
      case "all":
        return counts.entries + counts.invalid;
      case "custom":
        return counts.custom;
      case "blocked":
        return counts.blocked;
      case "disabled":
        return counts.disabled;
    }
  }

  function itemKey(item: ViewItem): string {
    return item.type === "group" ? `g${item.group.id}` : `l${item.index}`;
  }

  async function finish(run: () => Promise<HostsSaveOutcome>): Promise<void> {
    busy = true;
    outcome = null;
    error = null;
    try {
      outcome = await run();
    } catch (err: unknown) {
      error = message(err);
    } finally {
      busy = false;
    }
    // Whatever happened, show the file as it now is on disk.
    if (outcome && outcome.state !== "declined" && outcome.state !== "invalid") {
      await load();
    } else {
      backups = await hostsBackups().catch(() => backups);
    }
  }

  function save(): void {
    confirmSave = false;
    void finish(() => hostsSave(draftText));
  }

  function restore(): void {
    const target = restoreTarget;
    restoreTarget = null;
    if (target) void finish(() => hostsRestore(target.name));
  }

  async function reveal(name: string): Promise<void> {
    try {
      await hostsRevealBackup(name);
    } catch (err: unknown) {
      error = message(err);
    }
  }

  async function flush(): Promise<void> {
    flushing = true;
    flushOutput = null;
    error = null;
    try {
      flushOutput = await hostsFlushDns();
    } catch (err: unknown) {
      error = message(err);
    } finally {
      flushing = false;
    }
  }

  function outcomeText(result: HostsSaveOutcome): string {
    if (result.state === "failed") {
      return t("hosts.outcome.failed", { code: result.code });
    }
    return t(`hosts.outcome.${result.state}`, { backup: result.backup ?? "" });
  }

  function outcomeTone(result: HostsSaveOutcome): string {
    switch (result.state) {
      case "written":
        return "border-risk-safe/30 bg-surface-1 text-risk-safe";
      case "verifyFailed":
      case "failed":
      case "timedOut":
        return "border-risk-danger/30 bg-surface-1 text-risk-danger";
      default:
        return "border-risk-review/30 bg-surface-1 text-risk-review";
    }
  }
</script>

<div class="mx-auto flex max-w-5xl flex-col gap-4 px-8 py-8">
  <PageHeader
    title={manifest ? tModuleName(manifest.id, manifest.name) : MODULE_ID}
    info={manifest ? tModuleDescription(manifest.id, manifest.description) : undefined}
  />

  {#if error}
    <p class="rounded-xl border border-risk-danger/30 bg-surface-1 p-4 text-sm text-risk-danger">
      {error}
    </p>
  {/if}

  {#if doc === null}
    {#if !error}<LoadingNote text={t("hosts.loading")} />{/if}
  {:else}
    <!-- Status and the primary actions stay in view while the list scrolls. -->
    <section
      class="sticky top-0 z-10 flex flex-col gap-2 rounded-xl border border-surface-2 bg-surface-1/95 p-4 backdrop-blur"
    >
      <div class="flex flex-wrap items-center gap-2">
        <p class="min-w-0 flex-1 text-sm font-semibold tabular-nums" data-testid="hosts-summary">
          {t("hosts.summary", {
            entries: formatCount(counts.entries),
            custom: formatCount(counts.custom),
            blocklist: formatCount(counts.blocklist),
          })}
          {#if counts.disabled > 0}
            <span class="font-normal text-ink-muted">· {t("hosts.summaryOff", { count: formatCount(counts.disabled) })}</span>
          {/if}
        </p>
        <button
          type="button"
          class="btn-outline px-3! py-1.5!"
          disabled={!editable}
          aria-expanded={adding}
          onclick={() => (adding = !adding)}
        >
          {t("hosts.addEntry")}
        </button>
        <button type="button" class="btn-outline px-3! py-1.5!" disabled={history.length === 0 || busy} onclick={undo}>
          {t("hosts.undo")}
        </button>
        <button type="button" class="btn-outline px-3! py-1.5!" onclick={showBackups}>
          {t("hosts.backupsButton")}
        </button>
        <button type="button" class="btn-primary px-3! py-1.5!" disabled={!canSave} onclick={() => (confirmSave = true)}>
          {busy ? t("hosts.saving") : t("hosts.save")}
        </button>
      </div>

      {#if readOnly}
        <p class="text-sm text-risk-review">{t("hosts.readOnly", { reason: readOnly })}</p>
      {/if}
      {#if changed}
        <p class="flex flex-wrap items-center gap-2 text-sm text-risk-review" role="status">
          <span>{t("hosts.pending", { changes: summaryText(summary) })}</span>
          <button type="button" class="btn-ghost px-2! py-0.5! text-xs" disabled={busy} onclick={discard}>
            {t("hosts.discard")}
          </button>
        </p>
      {/if}
      {#if problems.length > 0}
        <p class="text-sm text-risk-danger" role="alert">
          {t("hosts.invalidCount", { count: formatCount(problems.length) })}
          {problems
            .slice(0, 3)
            .map((problem) =>
              problem.line === null ? tReason(problem) : t("hosts.invalid", { line: problem.line, reason: tReason(problem) }),
            )
            .join(" · ")}
        </p>
      {/if}
      {#if outcome}
        <p class="rounded-lg border p-3 text-sm leading-relaxed {outcomeTone(outcome)}" role="status">
          {outcomeText(outcome)}
        </p>
      {/if}

      {#if adding}
        <form
          class="flex flex-wrap items-end gap-2"
          onsubmit={(event) => {
            event.preventDefault();
            addEntry();
          }}
        >
          <input
            type="text"
            aria-label={t("hosts.addIp")}
            placeholder={t("hosts.addIp")}
            bind:value={newIp}
            disabled={!editable}
            class="w-40 rounded-lg border border-surface-3 bg-surface-0 px-3 py-1.5 font-mono text-sm text-ink"
          />
          <input
            type="text"
            aria-label={t("hosts.addNames")}
            placeholder={t("hosts.addNames")}
            bind:value={newNames}
            disabled={!editable}
            class="min-w-48 flex-1 rounded-lg border border-surface-3 bg-surface-0 px-3 py-1.5 font-mono text-sm text-ink"
          />
          <button
            type="submit"
            class="btn-primary px-3! py-1.5!"
            disabled={!editable || newIp.trim() === "" || newNames.trim() === ""}
          >
            {t("hosts.add")}
          </button>
        </form>
      {/if}
    </section>

    <section class="flex flex-col gap-3 rounded-xl border border-surface-2 bg-surface-1 p-4">
      <div class="flex flex-wrap items-center gap-2">
        <div class="relative min-w-56 flex-1">
          <Icon name="search" class="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-ink-faint" />
          <input
            type="search"
            class="w-full rounded-lg border border-surface-3 bg-surface-0 py-1.5 pr-3 pl-8 text-sm"
            placeholder={t("hosts.search")}
            aria-label={t("hosts.search")}
            bind:value={query}
          />
        </div>
        <div class="flex flex-wrap gap-1" role="radiogroup" aria-label={t("hosts.filterLabel")}>
          {#each FILTERS as id (id)}
            <button
              type="button"
              role="radio"
              aria-checked={filter === id}
              class="rounded-full border px-3 py-1 text-xs tabular-nums {filter === id
                ? 'border-accent bg-accent/15 text-ink'
                : 'border-surface-3 text-ink-muted hover:text-ink'}"
              onclick={() => (filter = id)}
            >
              {t(`hosts.filter.${id}`)} <span class="text-ink-faint">{formatCount(filterCount(id))}</span>
            </button>
          {/each}
        </div>
      </div>

      <div class="flex min-h-8 flex-wrap items-center gap-2 text-xs">
        {#if selected.size > 0}
          <span class="font-medium" role="status">{t("hosts.selected", { count: formatCount(selected.size) })}</span>
          <button type="button" class="btn-outline px-2! py-1! text-xs" disabled={!editable} onclick={() => commit(setEnabled(lines, selected, true), true)}>
            {t("hosts.turnOn")}
          </button>
          <button type="button" class="btn-outline px-2! py-1! text-xs" disabled={!editable} onclick={() => commit(setEnabled(lines, selected, false), true)}>
            {t("hosts.turnOff")}
          </button>
          <button type="button" class="btn-outline px-2! py-1! text-xs text-risk-danger" disabled={!editable} onclick={() => commit(removeLines(lines, selected))}>
            {t("hosts.remove")}
          </button>
          <button type="button" class="btn-ghost px-2! py-1! text-xs" onclick={() => (selected = new Set())}>
            {t("hosts.clearSelection")}
          </button>
        {:else if shownItems.length > 0}
          <button type="button" class="btn-ghost px-2! py-1! text-xs" disabled={!editable} onclick={() => select(shownItems, true)}>
            {t("hosts.selectShown", { count: formatCount(shownItems.length) })}
          </button>
        {/if}
      </div>

      {#if view.length === 0}
        <p class="py-8 text-center text-sm text-ink-faint">
          {counts.entries + counts.invalid === 0 ? t("hosts.entriesEmpty") : t("hosts.noMatches")}
        </p>
      {:else}
        <div
          bind:this={listEl}
          bind:clientHeight={viewHeight}
          onscroll={(event) => (scrollTop = event.currentTarget.scrollTop)}
          class="h-[max(320px,calc(100vh-380px))] overflow-y-auto rounded-lg border border-surface-2 bg-surface-0/40"
          role="list"
          data-testid="hosts-list"
        >
          <div class="relative" style="height: {view.length * ROW_HEIGHT}px">
            <div class="absolute inset-x-0 top-0" style="transform: translateY({first * ROW_HEIGHT}px)">
              {#each visible as item (itemKey(item))}
                {#if item.type === "group"}
                  {@const group = item.group}
                  <div
                    role="listitem"
                    class="flex items-center gap-2 border-b border-surface-2 bg-surface-2/50 px-2 text-sm"
                    style="height: {ROW_HEIGHT}px"
                  >
                    <button
                      type="button"
                      class="rounded p-1 text-ink-muted hover:text-ink"
                      aria-expanded={item.open}
                      aria-label={item.open ? t("hosts.group.collapse") : t("hosts.group.expand")}
                      onclick={() => toggleGroup(group)}
                    >
                      <Icon name="chevron-right" class="size-4 transition-transform {item.open ? 'rotate-90' : ''}" />
                    </button>
                    <input
                      type="checkbox"
                      class="size-4 accent-accent"
                      aria-label={t("hosts.group.select")}
                      checked={allSelected(item.items)}
                      disabled={!editable}
                      onchange={(event) => select(item.items, event.currentTarget.checked)}
                    />
                    <button type="button" class="min-w-0 flex-1 truncate text-left font-medium" onclick={() => toggleGroup(group)}>
                      {group.title ?? t("hosts.group.untitled")}
                    </button>
                    {#if group.blocklist}
                      <span class="rounded-full bg-surface-3 px-2 py-0.5 text-[11px] text-ink-muted">{t("hosts.group.blocklist")}</span>
                    {/if}
                    <span class="text-xs tabular-nums text-ink-faint">
                      {item.items.length === group.items.length
                        ? group.items.length === 1
                          ? t("hosts.group.one")
                          : t("hosts.group.count", { count: formatCount(group.items.length) })
                        : t("hosts.group.matchCount", {
                            shown: formatCount(item.items.length),
                            count: formatCount(group.items.length),
                          })}
                    </span>
                    <button
                      type="button"
                      class="btn-ghost px-2! py-1! text-xs"
                      disabled={!editable}
                      onclick={() => commit(setEnabled(lines, group.items, !anyOn(group.items)), true)}
                    >
                      {anyOn(group.items) ? t("hosts.group.allOff") : t("hosts.group.allOn")}
                    </button>
                    <button
                      type="button"
                      class="btn-ghost px-2! py-1! text-xs text-risk-danger"
                      disabled={!editable}
                      onclick={() => commit(removeGroup(lines, group))}
                    >
                      {t("hosts.group.remove")}
                    </button>
                  </div>
                {:else}
                  {@const row = rows[item.index]}
                  <div
                    role="listitem"
                    class="flex items-center gap-2 border-b border-surface-2/60 pr-2 pl-9 text-sm hover:bg-surface-2/30"
                    style="height: {ROW_HEIGHT}px"
                  >
                    <input
                      type="checkbox"
                      class="size-4 accent-accent"
                      aria-label={t("hosts.selectLine", { line: item.index + 1 })}
                      checked={selected.has(item.index)}
                      disabled={!editable}
                      onchange={(event) => select([item.index], event.currentTarget.checked)}
                    />
                    {#if editing === item.index}
                      <input
                        data-edit
                        type="text"
                        aria-label={t("hosts.editLine", { line: item.index + 1 })}
                        class="min-w-0 flex-1 rounded border border-accent bg-surface-0 px-2 py-1 font-mono text-sm"
                        bind:value={editText}
                        onblur={finishEdit}
                        onkeydown={(event) => {
                          if (event.key === "Enter") finishEdit();
                          if (event.key === "Escape") editing = null;
                        }}
                      />
                    {:else if row.kind === "entry"}
                      <button
                        type="button"
                        role="switch"
                        aria-checked={row.on}
                        aria-label={row.on ? t("hosts.turnOff") : t("hosts.turnOn")}
                        title={row.on ? t("hosts.enabled") : t("hosts.disabled")}
                        disabled={!editable}
                        class="relative h-4 w-7 shrink-0 rounded-full transition-colors {row.on ? 'bg-risk-safe' : 'bg-surface-3'}"
                        onclick={() => commit(setEnabled(lines, [item.index], !row.on), true)}
                      >
                        <span class="absolute top-0.5 size-3 rounded-full bg-white transition-all {row.on ? 'left-3.5' : 'left-0.5'}"></span>
                      </button>
                      <span class="w-32 shrink-0 truncate font-mono text-xs {row.on ? '' : 'text-ink-faint'}">{row.ip}</span>
                      <span class="min-w-0 flex-1 truncate font-mono text-sm {row.on ? '' : 'text-ink-faint'}">
                        <span class={row.on ? "" : "line-through"}>{row.names.join(" ")}</span>
                        {#if row.note}<span class="ml-2 font-sans text-xs text-ink-faint"># {row.note}</span>{/if}
                      </span>
                    {:else}
                      <span class="rounded bg-risk-danger/15 px-1.5 py-0.5 text-[11px] text-risk-danger">{t("hosts.invalidRow")}</span>
                      <span class="min-w-0 flex-1 truncate font-mono text-sm text-risk-danger">{lines[item.index]}</span>
                    {/if}
                    {#if editing !== item.index}
                      <button
                        type="button"
                        class="rounded p-1 text-ink-faint hover:text-ink"
                        aria-label={t("hosts.editLine", { line: item.index + 1 })}
                        title={t("hosts.edit")}
                        disabled={!editable}
                        onclick={() => startEdit(item.index)}
                      >
                        <Icon name="pencil" class="size-4" />
                      </button>
                      <button
                        type="button"
                        class="rounded p-1 text-ink-faint hover:text-risk-danger"
                        aria-label={t("hosts.removeLine", { line: item.index + 1 })}
                        title={t("hosts.remove")}
                        disabled={!editable}
                        onclick={() => commit(removeLines(lines, [item.index]))}
                      >
                        <Icon name="x" class="size-4" />
                      </button>
                    {/if}
                  </div>
                {/if}
              {/each}
            </div>
          </div>
        </div>
      {/if}
    </section>

    <details class="rounded-xl border border-surface-2 bg-surface-1 p-4" bind:open={diffOpen}>
      <summary class="cursor-pointer text-sm font-medium">{t("hosts.diffTitle")}</summary>
      {#if diffOpen}
        {#if changed && preview && fresh}
          <pre class="mt-3 max-h-80 overflow-auto rounded-lg bg-surface-0 p-3 font-mono text-xs leading-relaxed">{#each preview.diff.slice(0, DIFF_ROWS_SHOWN) as row, index (index)}{#if row.op === "gap"}<span class="text-ink-faint">{t("hosts.gap", { lines: row.lines })}</span>
{:else if row.op === "added"}<span class="text-risk-safe">+ {row.text}</span>
{:else if row.op === "removed"}<span class="text-risk-danger">- {row.text}</span>
{:else}<span class="text-ink-muted">  {row.text}</span>
{/if}{/each}{#if preview.diff.length > DIFF_ROWS_SHOWN}<span class="text-ink-faint">{t("hosts.diffMore", { count: formatCount(preview.diff.length - DIFF_ROWS_SHOWN) })}</span>{/if}</pre>
        {:else}
          <p class="mt-3 text-sm text-ink-faint">{t("hosts.noChanges")}</p>
        {/if}
      {/if}
    </details>

    <details class="rounded-xl border border-surface-2 bg-surface-1 p-4" bind:open={textOpen}>
      <summary class="cursor-pointer text-sm font-medium">{t("hosts.advancedText")}</summary>
      {#if textOpen}
        <textarea
          value={draftText}
          aria-label={t("hosts.textLabel")}
          readonly={!editable}
          spellcheck="false"
          rows="18"
          class="mt-3 w-full rounded-lg border border-surface-3 bg-surface-0 p-3 font-mono text-sm text-ink"
          onfocus={() => (history = [...history.slice(-(HISTORY_LIMIT - 1)), lines])}
          oninput={(event) => (lines = event.currentTarget.value.split("\n"))}
        ></textarea>
      {/if}
    </details>

    <section bind:this={backupsEl} class="flex scroll-mt-4 flex-col gap-3 rounded-xl border border-surface-2 bg-surface-1 p-6">
      <span class="text-xs font-medium uppercase tracking-wider text-ink-faint">
        {t("hosts.backupsTitle")}
      </span>
      {#if backups.length === 0}
        <p class="text-sm text-ink-faint">{t("hosts.backupsEmpty")}</p>
      {:else}
        <ul class="flex flex-col divide-y divide-surface-2">
          {#each backups as backup (backup.name)}
            <li class="flex items-center gap-3 py-2">
              <div class="flex min-w-0 flex-1 flex-col">
                <span class="text-sm">{formatDateTime(backup.takenAt)}</span>
                <span class="truncate font-mono text-xs text-ink-faint">{backup.name}</span>
              </div>
              <button
                type="button"
                class="btn-outline px-3! py-1.5!"
                disabled={readOnly !== null || busy}
                onclick={() => (restoreTarget = backup)}
              >
                {t("hosts.restore")}
              </button>
              <button type="button" class="btn-outline px-3! py-1.5!" onclick={() => reveal(backup.name)}>
                {t("hosts.reveal")}
              </button>
            </li>
          {/each}
        </ul>
      {/if}
      <details class="group">
        <summary class="cursor-pointer text-xs text-ink-faint hover:text-ink">
          {t("hosts.uacSummary")}
        </summary>
        <p class="mt-2 rounded-xl bg-surface-2/60 p-4 text-sm leading-relaxed text-ink-muted">
          {t("hosts.uacNotice")}
        </p>
      </details>
    </section>

    <section class="flex flex-col items-start gap-3 rounded-xl border border-surface-2 bg-surface-1 p-6">
      <span class="text-xs font-medium uppercase tracking-wider text-ink-faint">
        {t("hosts.fileLabel")}
      </span>
      <p class="select-text break-all font-mono text-sm">{doc.path}</p>
      <p class="text-xs text-ink-muted">
        {doc.exists
          ? t("hosts.format", { encoding: doc.encoding, lineEnding: doc.lineEnding })
          : t("hosts.missing")}
      </p>
      <p class="text-sm leading-relaxed text-ink-muted">{t("hosts.flushHint")}</p>
      <code class="select-text rounded bg-surface-0 px-2 py-1 font-mono text-xs">{doc.flushDnsCommand}</code>
      <button type="button" class="btn-outline px-3! py-1.5!" disabled={flushing} onclick={flush}>
        {flushing ? t("hosts.flushing") : t("hosts.flush")}
      </button>
      {#if flushOutput !== null}
        <pre class="w-full overflow-auto rounded-lg bg-surface-0 p-3 font-mono text-xs" role="status">{flushOutput}</pre>
      {/if}
    </section>
  {/if}
</div>

<ConfirmDialog
  open={confirmSave}
  title={t("hosts.confirmTitle")}
  message={`${t("hosts.confirmChanges", { changes: summaryText(summary) })} ${t("hosts.confirmBody")}`}
  note={t("hosts.confirmNote")}
  detail={doc?.path}
  confirmLabel={t("hosts.confirmSave")}
  onconfirm={save}
  oncancel={() => (confirmSave = false)}
/>

<ConfirmDialog
  open={restoreTarget !== null}
  title={t("hosts.restoreTitle")}
  message={t("hosts.restoreBody", { date: restoreTarget ? formatDateTime(restoreTarget.takenAt) : "" })}
  detail={restoreTarget?.name}
  confirmLabel={t("hosts.restore")}
  onconfirm={restore}
  oncancel={() => (restoreTarget = null)}
/>
