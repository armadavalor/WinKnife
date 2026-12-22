<!--
  Displays as one card: a to-scale map of the screens that are on, a switch per
  screen, the four Windows + P modes, saved presets and undo. A layout this PC
  has not shown before is confirmed in a native question, so it can also be
  answered (or time out) when this window is on a screen that went dark.
  Used by /displays and by /desktop.
-->
<script lang="ts">
  import { onMount } from "svelte";

  import {
    changeDisplays,
    deleteDisplayPreset,
    displaysView,
    onDisplaysChanged,
    openWirelessDisplays,
    saveDisplayPreset,
  } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import LoadingNote from "$lib/components/LoadingNote.svelte";
  import TitleInfo from "$lib/components/TitleInfo.svelte";
  import { t, tDynamic } from "$lib/i18n";
  import { isApiError, type DisplayChange, type DisplayRow, type DisplaysView, type DisplayTopology } from "$lib/types";

  const MODES: readonly DisplayTopology[] = ["internal", "clone", "extend", "external"];

  let view = $state<DisplaysView | null>(null);
  let loadFailed = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let note = $state<string | null>(null);
  let presetName = $state("");

  const displays = $derived(view?.displays ?? []);
  const activeCount = $derived(displays.filter((display) => display.placement).length);

  // Mirrored screens share one rectangle on the map.
  const map = $derived.by(() => {
    const tiles: { x: number; y: number; width: number; height: number; names: string[] }[] = [];
    for (const display of displays) {
      const place = display.placement;
      if (!place) continue;
      const same = tiles.find((tile) => tile.x === place.x && tile.y === place.y);
      if (same) same.names.push(nameOf(display));
      else tiles.push({ x: place.x, y: place.y, width: place.width, height: place.height, names: [nameOf(display)] });
    }
    const left = Math.min(...tiles.map((tile) => tile.x));
    const top = Math.min(...tiles.map((tile) => tile.y));
    const width = Math.max(...tiles.map((tile) => tile.x + tile.width)) - left;
    const height = Math.max(...tiles.map((tile) => tile.y + tile.height)) - top;
    return { tiles, left, top, width, height };
  });

  function nameOf(display: DisplayRow): string {
    return display.name ?? t(display.internal ? "displays.builtIn" : "displays.unnamed");
  }

  function modeOf(display: DisplayRow): string {
    const place = display.placement;
    if (!place) return t("desktop.off");
    const [rate, per] = place.refresh;
    const size = `${place.width} × ${place.height}`;
    return per ? `${size}, ${Math.round(rate / per)} Hz` : size;
  }

  async function refresh() {
    try {
      view = await displaysView();
      loadFailed = false;
    } catch {
      loadFailed = true;
    }
  }

  async function run(action: () => Promise<string | null>) {
    busy = true;
    error = null;
    note = null;
    try {
      note = await action();
    } catch (cause) {
      const code = isApiError(cause) ? cause.code : "";
      error = tDynamic(`displays.error.${code}`, t("displays.error.displays_failed"));
    }
    await refresh();
    busy = false;
  }

  const change = (request: DisplayChange) =>
    run(async () => ((await changeDisplays(request)) ? null : t("displays.reverted")));

  onMount(() => {
    void refresh();
    const listening = onDisplaysChanged(() => void refresh());
    return () => void listening.then((stop) => stop());
  });
</script>

<section
  id="displays"
  aria-labelledby="displays-title"
  class="flex scroll-mt-6 flex-col gap-4 rounded-2xl border border-surface-3/60 panel p-5 shadow-sm"
>
  <header class="flex flex-wrap items-center justify-between gap-4">
    <h2 id="displays-title" class="flex items-center gap-2.5 text-lg font-semibold text-ink">
      <Icon name="monitor" class="size-5 text-accent" />
      {t("module.displays.name")}
    </h2>
    <div class="flex items-center gap-2">
      <button type="button" class="btn-ghost gap-1.5" onclick={() => void run(async () => (await openWirelessDisplays(), null))}>
        <Icon name="cast" class="size-4" />
        {t("displays.wireless")}
      </button>
      <button type="button" class="btn-outline" disabled={busy || !view?.canUndo} onclick={() => void change({ kind: "undo" })}>
        {t("displays.undo")}
      </button>
    </div>
  </header>

  {#if loadFailed}
    <div role="alert" class="flex flex-wrap items-center gap-3 text-sm text-risk-danger">
      <p>{t("displays.loadFailed")}</p>
      <button type="button" class="btn-outline" onclick={() => void refresh()}>{t("desktop.retry")}</button>
    </div>
  {:else if !view}
    <LoadingNote text={t("displays.loading")} />
  {:else}
    <div class="grid items-center gap-5 md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
      <div class="grid min-h-36 place-items-center rounded-xl border border-surface-3 bg-surface-0 p-4" aria-hidden="true">
        {#if map.tiles.length > 0}
          <div
            class="relative max-w-full"
            style="aspect-ratio: {map.width} / {map.height}; width: min(100%, {(8 * map.width) / map.height}rem)"
          >
            {#each map.tiles as tile (`${tile.x},${tile.y}`)}
              <div
                class="absolute p-0.5"
                style="left: {((tile.x - map.left) / map.width) * 100}%; top: {((tile.y - map.top) / map.height) * 100}%; width: {(tile.width / map.width) * 100}%; height: {(tile.height / map.height) * 100}%"
              >
                <div class="grid size-full place-items-center overflow-hidden rounded-md border-2 border-accent bg-accent-soft p-1 text-center text-xs font-semibold text-ink">
                  <span class="line-clamp-2 [overflow-wrap:anywhere]">{tile.names.join(" = ")}</span>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <ul class="flex flex-col gap-1">
        {#each displays as display (display.id)}
          {@const on = display.placement !== null}
          <li>
            <label class="flex items-center gap-3 rounded-lg px-2 py-2 hover:bg-surface-2">
              <span class="min-w-0 flex-1">
                <span class="block truncate text-sm font-medium text-ink">{nameOf(display)}</span>
                <span class="block text-xs tabular-nums text-ink-muted">{modeOf(display)}</span>
              </span>
              <input
                type="checkbox"
                class="switch"
                checked={on}
                disabled={busy || (on && activeCount === 1)}
                onchange={(event) => {
                  // Windows decides; the switch follows the real state after it.
                  event.currentTarget.checked = on;
                  void change({ kind: "display", id: display.id, on: !on });
                }}
              />
            </label>
          </li>
        {/each}
      </ul>
    </div>

    <div class="grid grid-cols-2 gap-2 lg:grid-cols-4" role="group" aria-label={t("displays.modes")}>
      {#each MODES as mode (mode)}
        <button
          type="button"
          class="rounded-xl border px-3 py-2.5 text-sm font-medium outline-none transition-colors focus-visible:outline-2 focus-visible:outline-accent disabled:cursor-default {view.topology === mode
            ? 'border-accent bg-accent-soft text-ink'
            : 'border-surface-3 text-ink-muted enabled:hover:bg-surface-2 enabled:hover:text-ink disabled:opacity-60'}"
          aria-pressed={view.topology === mode}
          disabled={busy || displays.length < 2}
          onclick={() => void change({ kind: "topology", topology: mode })}
        >
          {t(`displays.mode.${mode}`)}
        </button>
      {/each}
    </div>

    <div class="flex flex-col gap-3 border-t border-surface-3 pt-4">
      <div class="flex flex-wrap items-center gap-2">
        <TitleInfo title={t("displays.presets")} info={t("displays.presetsHint")} tag="h3" />
        <form
          class="ml-auto flex flex-wrap gap-2"
          onsubmit={(event) => {
            event.preventDefault();
            const name = presetName.trim();
            if (!name || busy) return;
            void run(async () => {
              await saveDisplayPreset(name);
              presetName = "";
              return t("displays.saved", { name });
            });
          }}
        >
          <input
            class="w-44 rounded-lg border border-surface-3 bg-surface-2 px-3 py-1.5 text-sm text-ink placeholder:text-ink-muted"
            aria-label={t("displays.presetName")}
            placeholder={t("displays.presetName")}
            bind:value={presetName}
            maxlength="60"
            required
          />
          <button type="submit" class="btn-outline" disabled={busy || !presetName.trim()}>{t("displays.savePreset")}</button>
        </form>
      </div>
      <div class="flex flex-wrap items-center gap-2 empty:hidden">
        {#each view.presets as preset (preset.id)}
          <span class="flex items-center rounded-lg border {preset.current ? 'border-accent bg-accent-soft' : 'border-surface-3'}">
            <button
              type="button"
              class="rounded-l-lg px-3 py-1.5 text-sm font-medium text-ink outline-none enabled:hover:bg-surface-2 focus-visible:outline-2 focus-visible:outline-accent disabled:opacity-60"
              disabled={busy || !preset.available}
              aria-pressed={preset.current}
              title={preset.available ? undefined : t("displays.error.displays_not_connected")}
              onclick={() => void change({ kind: "preset", id: preset.id })}
            >
              {preset.name}
            </button>
            <button
              type="button"
              class="rounded-r-lg p-2 text-ink-muted outline-none hover:bg-surface-2 hover:text-ink focus-visible:outline-2 focus-visible:outline-accent"
              disabled={busy}
              aria-label={t("displays.deletePreset", { name: preset.name })}
              onclick={() => void run(async () => (await deleteDisplayPreset(preset.id), null))}
            >
              <Icon name="x" class="size-3.5" />
            </button>
          </span>
        {/each}
      </div>
      {#if error}
        <p role="alert" class="text-sm text-risk-danger">{error}</p>
      {:else if note}
        <p role="status" class="text-sm text-ink-muted">{note}</p>
      {/if}
    </div>
  {/if}
</section>
