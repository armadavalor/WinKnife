<script lang="ts">
  import { onMount } from "svelte";
  import { pickFolder, wallpaperGet, wallpaperImport, wallpaperSave, wallpaperUnlist } from "$lib/api";
  import PageHeader from "$lib/components/PageHeader.svelte";
  import { t } from "$lib/i18n";
  import type { WallpaperConfiguration, WallpaperPreferences } from "$lib/types";

  const frameRates = [15, 20, 30] as const;
  let config = $state<WallpaperConfiguration>();
  let busy = $state(false);
  let failed = $state(false);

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

  onMount(() => { void update(wallpaperGet); });
</script>

<div class="mx-auto flex max-w-5xl flex-col gap-6 px-8 py-8">
  <PageHeader title={t("module.wallpaper.name")} info={t("module.wallpaper.description")} />

  {#if failed}
    <p role="alert" class="rounded-xl border border-risk-review/30 bg-surface-1 p-4 text-sm text-risk-review">
      {t("wallpaper.error")}
    </p>
  {/if}

  {#if config}
    <fieldset disabled={busy} class="flex flex-col gap-4 rounded-xl border border-surface-2 bg-surface-1 p-6">
      <label class="flex items-center gap-3 text-sm text-ink">
        <input
          type="checkbox"
          role="switch"
          checked={config.preferences.enabled}
          onchange={(event) => save({ enabled: event.currentTarget.checked })}
        />
        {t("wallpaper.enabled")}
      </label>
      <label class="flex items-center gap-3 text-sm text-ink">
        <input
          type="checkbox"
          checked={config.preferences.pauseOnBattery}
          onchange={(event) => save({ pauseOnBattery: event.currentTarget.checked })}
        />
        {t("wallpaper.battery")}
      </label>
      <label class="flex items-center gap-3 text-sm text-ink">
        {t("wallpaper.fps")}
        <select
          class="rounded-lg border border-surface-2 bg-surface-1 px-2 py-1 text-sm text-ink"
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
    </fieldset>

    <fieldset disabled={busy} class="flex flex-col gap-3 rounded-xl border border-surface-2 bg-surface-1 p-6">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <h2 class="font-semibold text-ink">{t("wallpaper.packages")}</h2>
        <button class="btn-secondary" type="button" onclick={addFolder}>{t("wallpaper.add")}</button>
      </div>
      {#each config.packages as pack (pack.id)}
        <div class="flex items-center justify-between gap-4 border-t border-surface-2 py-3">
          <label class="flex items-center gap-3 text-sm text-ink">
            <input
              type="radio"
              name="wallpaper-package"
              checked={config.preferences.packageId === pack.id}
              onchange={() => save({ packageId: pack.id })}
            />
            <span>
              <span class="block font-medium">{pack.name}</span>
              <span class="block text-xs text-ink-muted">
                {t(pack.layout === "virtual-desktop" ? "wallpaper.virtualDesktop" : "wallpaper.perMonitor")}
              </span>
            </span>
          </label>
          {#if pack.id !== "pilot"}
            <button
              class="btn-secondary"
              type="button"
              onclick={() => void update(() => wallpaperUnlist(pack.id))}
            >{t("wallpaper.remove")}</button>
          {/if}
        </div>
      {/each}
    </fieldset>
  {/if}
</div>
