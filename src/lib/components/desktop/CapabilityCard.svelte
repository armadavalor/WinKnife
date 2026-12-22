<script lang="ts">
  import { getMonitorCapabilities } from "$lib/api";
  import { t } from "$lib/i18n";
  import type { MonitorBrightnessRow, MonitorCapabilities, MonitorControlRange } from "$lib/types";

  let { monitor, revision }: { monitor: MonitorBrightnessRow; revision: number } = $props();
  let open = $state(false);
  let loading = $state(false);
  let details = $state<MonitorCapabilities | null>(null);

  $effect(() => {
    const id = monitor.id;
    if (!open || monitor.internal) return;
    void revision;
    let current = true;
    loading = true;
    details = null;
    void getMonitorCapabilities(id)
      .then((result) => { if (current) details = result; })
      .catch(() => {})
      .finally(() => { if (current) loading = false; });
    return () => { current = false; };
  });

  function rangeText(range: MonitorControlRange | null) {
    return range ? `${range.min}–${range.max}` : t("monitorBrightness.unknown");
  }
</script>

<details class="border-t border-surface-2 pt-3 text-sm" ontoggle={(event) => { open = event.currentTarget.open; }}>
  <summary class="cursor-pointer font-medium">{t("monitorBrightness.capabilities")}</summary>
  <dl class="mt-2 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-ink-muted">
    <dt>{t("monitorBrightness.connection")}</dt>
    <dd>{t(!monitor.connectionKnown ? "monitorBrightness.unknown" : monitor.internal ? "monitorBrightness.internal" : "monitorBrightness.external")}</dd>
    <dt>DDC/CI</dt>
    <dd>{t(monitor.internal ? "monitorBrightness.no" : details || monitor.ddcResponded ? "monitorBrightness.yes" : "monitorBrightness.unknown")}</dd>
    <dt>{t("monitorBrightness.brightnessRange")}</dt>
    <dd>{rangeText(monitor.brightnessRange)}</dd>
    <dt>{t("monitorBrightness.contrastRange")}</dt>
    <dd>{monitor.internal ? t("monitorBrightness.no") : rangeText(monitor.contrastRange)}</dd>
    {#if !monitor.internal}
      <dt>{t("monitorBrightness.mccs")}</dt>
      <dd>{loading ? t("monitorBrightness.capabilitiesLoading") : details?.mccsVersion ?? t("monitorBrightness.unknown")}</dd>
      <dt>{t("monitorBrightness.vcp")}</dt>
      <dd>{loading ? t("monitorBrightness.capabilitiesLoading") : details?.vcpCodes.length ? details.vcpCodes.join(", ") : t("monitorBrightness.unknown")}</dd>
    {/if}
  </dl>
</details>
