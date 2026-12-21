<!--
  Asked when the window closes while something still runs from the tray and
  the user has not chosen yet. Escape cancels: the window stays open.
-->
<script lang="ts">
  import { onCloseRequested, windowCloseChoice } from "$lib/api";
  import { focusTrap } from "$lib/focusTrap";
  import { t } from "$lib/i18n";

  let open = $state(false);
  let remember = $state(false);
  let busy = $state(false);
  let failed = $state(false);

  $effect(() => {
    const listening = onCloseRequested(() => {
      remember = false;
      failed = false;
      open = true;
    });
    return () => void listening.then((unlisten) => unlisten());
  });

  async function choose(choice: "tray" | "quit") {
    busy = true;
    failed = false;
    try {
      await windowCloseChoice(choice, remember);
      open = false;
    } catch {
      failed = true;
    } finally {
      busy = false;
    }
  }
</script>

{#if open}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6">
    <div
      use:focusTrap={{ onescape: () => (open = false), trap: true }}
      class="flex w-full max-w-md flex-col gap-4 rounded-xl border border-surface-3 bg-surface-1 p-6 shadow-2xl outline-none"
      role="dialog"
      aria-modal="true"
      aria-labelledby="close-title"
      aria-describedby="close-body"
      tabindex="-1"
    >
      <h2 id="close-title" class="text-lg font-semibold tracking-tight text-ink">{t("closeDialog.title")}</h2>
      <p id="close-body" class="text-sm leading-relaxed text-ink-muted">{t("closeDialog.body")}</p>
      <label class="flex items-center gap-2 text-sm text-ink">
        <input type="checkbox" class="accent-accent" bind:checked={remember} />
        {t("closeDialog.remember")}
      </label>
      {#if failed}
        <p role="alert" class="text-sm text-risk-danger">{t("closeDialog.failed")}</p>
      {/if}
      <div class="flex justify-end gap-2">
        <button type="button" class="btn-outline" disabled={busy} onclick={() => void choose("quit")}>
          {t("closeDialog.quit")}
        </button>
        <button type="button" class="btn-primary" disabled={busy} onclick={() => void choose("tray")}>
          {t("closeDialog.tray")}
        </button>
      </div>
    </div>
  </div>
{/if}
