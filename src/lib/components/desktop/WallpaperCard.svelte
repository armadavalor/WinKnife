<!--
  Live wallpaper settings as one card: on/off, a preview of the chosen
  package, the package list behind "Change wallpaper", frame rate, battery
  pause and start-with-Windows. Used by /wallpaper and by /desktop.
-->
<script lang="ts">
  import { onMount } from "svelte";

  import {
    pickFolder,
    wallpaperGet,
    wallpaperImport,
    wallpaperSave,
    wallpaperSetLayout,
    wallpaperUnlist,
  } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import StartWithWindows from "$lib/components/StartWithWindows.svelte";
  import { t } from "$lib/i18n";
  import type { WallpaperConfiguration, WallpaperLayout, WallpaperPreferences } from "$lib/types";
  import { wallpaperThumbnailUrl } from "$lib/wallpaperThumbnail";

  const frameRates = [15, 20, 30] as const;
  const layouts = ["virtual-desktop", "per-monitor"] satisfies WallpaperLayout[];
  let config = $state<WallpaperConfiguration>();
  let busy = $state(false);
  let failed = $state(false);
  let choosing = $state(false);
  let thumbnail = $state<string | null>(null);

  const selected = $derived(config?.packages.find((pack) => pack.id === config?.preferences.packageId));

  // The preview follows the chosen package; a package without a thumbnail gets the placeholder.
  $effect(() => {
    const id = selected?.id;
    if (!id) return;
    let url: string | null = null;
    let current = true;
    void wallpaperThumbnailUrl(id).then((made) => {
      if (current) thumbnail = url = made;
      else if (made) URL.revokeObjectURL(made);
    });
    return () => {
      current = false;
      thumbnail = null;
      if (url) URL.revokeObjectURL(url);
    };
  });

  async function update(operation: () => Promise<WallpaperConfiguration | undefined>) {
    if (busy) return;
    busy = true;
    failed = false;
    try {
      const result = await operation();
      if (result) config = result;
    } catch {
      failed = true;
    } finally {
      busy = false;
    }
  }

  function save(change: Partial<WallpaperPreferences>) {
    if (!config) return;
    const preferences = { ...config.preferences, ...change };
    void update(() => wallpaperSave(preferences));
  }

  function addFolder() {
    void update(async () => {
      const [source] = await pickFolder();
      return source ? wallpaperImport(source) : undefined;
    });
  }

  onMount(() => {
    void update(wallpaperGet);
  });

  const rowClass = "flex items-center justify-between gap-4 text-sm text-ink";
  const selectClass = "rounded-lg border border-surface-3 bg-surface-2 px-2 py-1 text-sm text-ink";
</script>

<section
  id="wallpaper"
  aria-labelledby="wallpaper-title"
  class="flex scroll-mt-6 flex-col gap-4 rounded-2xl border border-surface-3 bg-surface-1 p-5 shadow-sm"
>
  <header class="flex items-center justify-between gap-4">
    <h2 id="wallpaper-title" class="flex items-center gap-2.5 text-lg font-semibold text-ink">
      <Icon name="image" class="size-5 text-accent" />
      {t("module.wallpaper.name")}
    </h2>
    {#if config}
      <label class="flex items-center gap-2 text-sm font-medium text-ink">
        <span aria-hidden="true">{config.preferences.enabled ? t("desktop.on") : t("desktop.off")}</span>
        <input
          type="checkbox"
          role="switch"
          class="switch"
          aria-label={t("wallpaper.enabled")}
          checked={config.preferences.enabled}
          disabled={busy}
          onchange={(event) => save({ enabled: event.currentTarget.checked })}
        />
      </label>
    {/if}
  </header>

  {#if failed}
    <p role="alert" class="rounded-lg border border-risk-review/40 bg-surface-2 px-3 py-2 text-sm text-risk-review">
      {t("wallpaper.error")}
    </p>
  {/if}

  {#if config}
    <div class="grid gap-5 md:grid-cols-2">
      <div class="relative aspect-video overflow-hidden rounded-xl border border-surface-3 bg-surface-2">
        {#if thumbnail}
          <img src={thumbnail} alt={t("desktop.wallpaperPreview", { name: selected?.name ?? "" })} class="size-full object-cover" />
        {:else}
          <div class="flex size-full flex-col items-center justify-center gap-2 text-ink-muted">
            <Icon name="image" class="size-8" />
            <span class="text-sm">{t("desktop.noPreview")}</span>
          </div>
        {/if}
        {#if !config.preferences.enabled}
          <span class="absolute left-3 top-3 rounded-md bg-surface-0 px-2 py-1 text-xs font-medium text-ink">
            {t("desktop.wallpaperOff")}
          </span>
        {/if}
      </div>

      <fieldset disabled={busy} class="flex flex-col gap-4">
        <legend class="sr-only">{t("desktop.wallpaperOptions")}</legend>
        <div class="flex items-center justify-between gap-4">
          <p class="min-w-0 truncate font-semibold text-ink">{selected?.name ?? "—"}</p>
          <button
            type="button"
            class="shrink-0 rounded-md px-1 text-sm font-medium text-accent underline-offset-2 outline-none hover:underline focus-visible:outline-2 focus-visible:outline-accent"
            aria-expanded={choosing}
            aria-controls="wallpaper-packages"
            onclick={() => (choosing = !choosing)}
          >
            {t("desktop.changeWallpaper")}
          </button>
        </div>
        <label class={rowClass}>
          {t("wallpaper.fps")}
          <select
            class={selectClass}
            value={config.preferences.fps}
            onchange={(event) => {
              const fps = frameRates.find((rate) => String(rate) === event.currentTarget.value);
              if (fps) save({ fps });
            }}
          >
            {#each frameRates as fps (fps)}
              <option value={fps}>{fps} FPS</option>
            {/each}
          </select>
        </label>
        <label class={rowClass}>
          {t("wallpaper.battery")}
          <input
            type="checkbox"
            role="switch"
            class="switch"
            checked={config.preferences.pauseOnBattery}
            onchange={(event) => save({ pauseOnBattery: event.currentTarget.checked })}
          />
        </label>
        <StartWithWindows />
      </fieldset>
    </div>

    {#if choosing}
      <fieldset id="wallpaper-packages" disabled={busy} class="flex flex-col gap-1 border-t border-surface-3 pt-4">
        <legend class="sr-only">{t("wallpaper.packages")}</legend>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <h3 class="text-sm font-semibold text-ink">{t("wallpaper.packages")}</h3>
          <button class="btn-secondary" type="button" onclick={addFolder}>{t("wallpaper.add")}</button>
        </div>
        <p class="text-xs text-ink-muted">{t("wallpaper.layoutHint")}</p>
        {#each config.packages as pack (pack.id)}
          <div class="flex flex-wrap items-center gap-4 border-t border-surface-2 py-2.5">
            <label class="flex min-w-0 flex-1 items-center gap-3 text-sm text-ink">
              <input
                type="radio"
                name="wallpaper-package"
                class="accent-accent"
                checked={config.preferences.packageId === pack.id}
                onchange={() => save({ packageId: pack.id })}
              />
              <span class="truncate font-medium">{pack.name}</span>
            </label>
            <label class="flex items-center gap-2 text-xs text-ink-muted">
              {t("wallpaper.layout")}
              <select
                class={selectClass}
                value={pack.layout}
                onchange={(event) => {
                  const layout = layouts.find((value) => value === event.currentTarget.value);
                  if (layout) void update(() => wallpaperSetLayout(pack.id, layout));
                }}
              >
                {#each layouts as layout (layout)}
                  <option value={layout}>
                    {t(layout === "virtual-desktop" ? "wallpaper.virtualDesktop" : "wallpaper.perMonitor")}
                  </option>
                {/each}
              </select>
            </label>
            {#if pack.id !== "pilot"}
              <button
                class="btn-ghost"
                type="button"
                aria-label={t("desktop.removePackage", { name: pack.name })}
                onclick={() => void update(() => wallpaperUnlist(pack.id))}
              >{t("wallpaper.remove")}</button>
            {/if}
          </div>
        {/each}
      </fieldset>
    {/if}
  {/if}
</section>
