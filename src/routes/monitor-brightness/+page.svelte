<script lang="ts">
  import { onMount } from "svelte";
  import { listMonitorBrightness, onMonitorBrightnessChanged } from "$lib/api";
  import EmptyState from "$lib/components/EmptyState.svelte";
  import LoadingNote from "$lib/components/LoadingNote.svelte";
  import PageHeader from "$lib/components/PageHeader.svelte";
  import { t } from "$lib/i18n";
  import { queueMonitorBrightness } from "$lib/stores/monitorBrightness";
  import type { MonitorBrightnessRow } from "$lib/types";

  let monitors = $state<MonitorBrightnessRow[]>([]);
  let drafts = $state<Record<string, { percent: number; revision: number }>>({});
  let failed = $state<Record<string, boolean>>({});
  let loading = $state(true);
  let loadFailed = $state(false);
  let active = false;
  let refreshRequested = false;
  let reading = false;
  let revision = 0;
  let refreshTimer: ReturnType<typeof setTimeout> | undefined;

  const controllable = $derived(monitors.filter((monitor) => monitor.percent !== null));
  const values = $derived(controllable.map((monitor) => drafts[monitor.id]?.percent ?? monitor.percent ?? 0));
  const together = $derived(values[0] ?? 0);
  const mixed = $derived(values.some((value) => value !== together));

  async function refresh() {
    refreshRequested = true;
    if (!active || reading || Object.keys(drafts).length > 0) return;
    refreshRequested = false;
    reading = true;
    loading = true;
    loadFailed = false;
    try {
      const rows = await listMonitorBrightness();
      if (active) {
        monitors = rows;
        failed = {};
      }
    } catch {
      if (active) loadFailed = true;
    } finally {
      reading = false;
      if (active) {
        loading = false;
        if (refreshRequested) void refresh();
      }
    }
  }

  function change(id: string, percent: number) {
    const requested = ++revision;
    drafts[id] = { percent, revision: requested };
    failed[id] = false;
    queueMonitorBrightness(id, percent, (applied) => {
      if (!active) return;
      const monitor = monitors.find((item) => item.id === id);
      if (monitor && applied !== null) monitor.percent = applied;
      if (drafts[id]?.revision === requested) {
        delete drafts[id];
        failed[id] = applied === null;
      }
      if (refreshRequested && Object.keys(drafts).length === 0) void refresh();
    });
  }

  onMount(() => {
    active = true;
    let unsubscribe: (() => void) | undefined;
    void onMonitorBrightnessChanged(() => {
      clearTimeout(refreshTimer);
      refreshTimer = setTimeout(() => void refresh(), 250);
    }).then((stop) => {
      if (active) unsubscribe = stop;
      else stop();
    }).catch(() => {}).finally(() => {
      if (active) void refresh();
    });
    return () => {
      active = false;
      clearTimeout(refreshTimer);
      unsubscribe?.();
    };
  });
</script>

<div class="mx-auto flex max-w-5xl flex-col gap-6 px-8 py-8">
  <PageHeader title={t("module.monitor-brightness.name")} info={t("module.monitor-brightness.description")} />
  <div class="flex items-center justify-end">
    <button type="button" class="btn-outline" disabled={loading} onclick={() => void refresh()}>
      {t("monitorBrightness.refresh")}
    </button>
  </div>

  {#if loadFailed}
    <p role="alert" class="text-sm text-risk-danger">{t("monitorBrightness.loadFailed")}</p>
  {:else if loading && monitors.length === 0}
    <LoadingNote text={t("monitorBrightness.loading")} />
  {:else if monitors.length === 0}
    <EmptyState message={t("monitorBrightness.empty")} />
  {/if}

  {#if controllable.length > 0}
    <label class="flex flex-col gap-3 rounded-xl border border-surface-2 bg-surface-1 p-5">
      <span class="flex justify-between gap-4 text-sm font-medium">
        {t("monitorBrightness.all")}
        <span class="tabular-nums">{mixed ? t("monitorBrightness.mixed") : t("monitorBrightness.percent", { value: together })}</span>
      </span>
      <input
        type="range" min="0" max="100" value={together} disabled={loading || loadFailed}
        aria-valuetext={mixed ? t("monitorBrightness.mixed") : t("monitorBrightness.percent", { value: together })}
        oninput={(event) => {
          for (const monitor of controllable) change(monitor.id, event.currentTarget.valueAsNumber);
        }}
      />
    </label>
  {/if}

  {#each monitors as monitor (monitor.id)}
    {@const name = monitor.name === `Display ${monitor.number}`
      ? t("monitorBrightness.display", { number: monitor.number })
      : monitor.name}
    {@const percent = drafts[monitor.id]?.percent ?? monitor.percent}
    <div class="flex flex-col gap-2 rounded-xl border border-surface-2 bg-surface-1 p-5">
      <label class="flex flex-col gap-3">
        <span class="flex justify-between gap-4 text-sm font-medium">
          {name}
          {#if percent !== null}
            <span class="tabular-nums">{t("monitorBrightness.percent", { value: percent })}</span>
          {/if}
        </span>
        <input
          type="range" min="0" max="100" value={percent ?? 0}
          disabled={percent === null || loading || loadFailed}
          aria-describedby={percent === null ? `brightness-help-${monitor.number}` : undefined}
          oninput={(event) => change(monitor.id, event.currentTarget.valueAsNumber)}
        />
      </label>
      {#if percent === null}
        <p id={`brightness-help-${monitor.number}`} class="text-sm text-ink-muted">
          {t(monitor.internal ? "monitorBrightness.internalUnavailable" : "monitorBrightness.ddcUnavailable")}
        </p>
      {:else if failed[monitor.id]}
        <p role="alert" class="text-sm text-risk-danger">{t("monitorBrightness.writeFailed")}</p>
      {/if}
    </div>
  {/each}
</div>
