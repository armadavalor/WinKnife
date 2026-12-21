<!--
  Dashboard row for the Desktop page: wallpaper, taskbar style and brightness.
  Each part opens its Desktop card; the brightness slider works where it is and,
  with several displays, moves them all the way the brightness card's
  "All displays together" choice says.
-->
<script lang="ts">
  import { onMount } from "svelte";

  import { listMonitorBrightness, taskbarStyleGet, wallpaperGet } from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import { t } from "$lib/i18n";
  import { groupBrightness, readSyncMode, SYNC_MODE_KEY } from "$lib/brightnessQueue";
  import { queueMonitorBrightness } from "$lib/stores/monitorBrightness";
  import type { MonitorBrightnessRow, TaskbarStatus, WallpaperConfiguration } from "$lib/types";
  import { wallpaperThumbnailUrl } from "$lib/wallpaperThumbnail";

  let wallpaper = $state<WallpaperConfiguration | null>(null);
  let taskbar = $state<TaskbarStatus | null>(null);
  let monitors = $state<MonitorBrightnessRow[]>([]);
  let values = $state<number[]>([]);
  /** Values when the current drag started; Keep differences moves from these. */
  let gesture: number[] | null = null;
  let writeFailed = $state(false);
  let thumbnail = $state<string | null>(null);
  let loaded = $state(false);

  const pack = $derived(wallpaper?.packages.find((p) => p.id === wallpaper?.preferences.packageId));

  onMount(() => {
    let active = true;
    let url: string | null = null;
    // Writes queued on the Desktop page may still be running: read brightness after them.
    const displays = queueMonitorBrightness.whenIdle().then(listMonitorBrightness);
    void Promise.allSettled([wallpaperGet(), taskbarStyleGet(), displays]).then(
      async ([wp, tb, displays]) => {
        if (!active) return;
        wallpaper = wp.status === "fulfilled" ? wp.value : null;
        taskbar = tb.status === "fulfilled" ? tb.value : null;
        monitors = displays.status === "fulfilled" ? displays.value.filter((d) => d.percent !== null) : [];
        values = monitors.map((d) => d.percent ?? 0);
        loaded = true;
        const id = wallpaper?.preferences.packageId;
        const made = id ? await wallpaperThumbnailUrl(id) : null;
        if (active) thumbnail = url = made;
        else if (made) URL.revokeObjectURL(made);
      },
    );
    return () => {
      active = false;
      if (url) URL.revokeObjectURL(url);
    };
  });

  function setBrightness(position: number) {
    gesture ??= [...values];
    const next = groupBrightness(gesture, position, readSyncMode(localStorage.getItem(SYNC_MODE_KEY)));
    writeFailed = false;
    monitors.forEach((display, index) => {
      if (next[index] === values[index]) return;
      queueMonitorBrightness(display.id, next[index], (applied) => {
        if (applied === null) writeFailed = true;
      });
    });
    values = next;
  }

  const brightnessLabel = $derived(
    monitors.length > 1
      ? t("desktop.brightnessAll")
      : monitors.length === 1
        ? t("desktop.brightnessOf", { number: monitors[0].number })
        : t("module.monitor-brightness.name"),
  );
  // Every display's value, so Keep differences shows what it kept.
  const brightnessText = $derived(
    [...new Set(values)].length === 1
      ? t("monitorBrightness.percent", { value: values[0] })
      : values.map((value) => t("monitorBrightness.percent", { value })).join(" · "),
  );

  const wallpaperText = $derived.by(() => {
    if (!wallpaper) return loaded ? t("desktop.unavailable") : "…";
    if (!wallpaper.preferences.enabled) return t("desktop.off");
    return t("desktop.wallpaperSummary", { name: pack?.name ?? "—", fps: wallpaper.preferences.fps });
  });
  const taskbarText = $derived.by(() => {
    if (!taskbar) return loaded ? t("desktop.unavailable") : "…";
    return t(`taskbarStyle.${taskbar.settings.enabled ? taskbar.settings.mode : "normal"}`);
  });
  const partClass =
    "flex min-w-0 items-center gap-3 rounded-xl p-2 outline-none transition-colors hover:bg-surface-2 focus-visible:outline-2 focus-visible:outline-accent";
</script>

<div class="grid items-center gap-2 rounded-2xl border border-surface-3 bg-surface-1 p-3 shadow-sm md:grid-cols-[minmax(0,1.2fr)_minmax(0,0.8fr)_minmax(0,1.4fr)]">
  <a href="/desktop#wallpaper" class={partClass}>
    <span class="grid h-14 w-24 shrink-0 place-items-center overflow-hidden rounded-lg border border-surface-3 bg-surface-2">
      {#if thumbnail}
        <img src={thumbnail} alt="" class="size-full object-cover" />
      {:else}
        <Icon name="image" class="size-6 text-ink-muted" />
      {/if}
    </span>
    <span class="min-w-0">
      <span class="block text-sm font-semibold text-ink">{t("module.wallpaper.name")}</span>
      <span class="block truncate text-sm text-ink-muted">{wallpaperText}</span>
    </span>
  </a>

  <a href="/desktop#taskbar-style" class="{partClass} md:border-l md:border-surface-3 md:rounded-l-none md:pl-4">
    <Icon name="panel-bottom" class="size-5 shrink-0 text-accent" />
    <span class="min-w-0">
      <span class="block text-sm font-semibold text-ink">{t("desktop.taskbar")}</span>
      <span class="block truncate text-sm text-ink-muted">{taskbarText}</span>
    </span>
  </a>

  <div class="flex min-w-0 flex-col gap-1.5 p-2 md:border-l md:border-surface-3 md:pl-4">
    <a
      href="/desktop#monitor-brightness"
      class="flex items-center gap-2 self-start rounded-md text-sm font-semibold text-ink outline-none hover:underline focus-visible:outline-2 focus-visible:outline-accent"
    >
      <Icon name="sun" class="size-4 shrink-0 text-accent" />
      {brightnessLabel}
    </a>
    {#if monitors.length > 0}
      <div class="flex items-center gap-3">
        <input
          type="range"
          min="0"
          max="100"
          class="min-w-0 flex-1 accent-accent"
          value={values[0]}
          aria-label={brightnessLabel}
          aria-valuetext={brightnessText}
          oninput={(event) => setBrightness(event.currentTarget.valueAsNumber)}
          onchange={() => (gesture = null)}
        />
        <span class="shrink-0 text-right text-sm tabular-nums text-ink">{brightnessText}</span>
      </div>
      {#if writeFailed}
        <p role="alert" class="text-xs text-risk-danger">{t("desktop.brightnessFailed")}</p>
      {/if}
    {:else}
      <p class="text-sm text-ink-muted">{loaded ? t("desktop.noAdjustable") : "…"}</p>
    {/if}
  </div>
</div>
