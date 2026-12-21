<!--
  Dashboard: what this machine looks like right now.

  Every number here comes from something that actually happened — a scan that
  ran, a batch that is held, a timer that is armed. A module that has never been
  run says so and offers to run; it does not show a zero, because a zero reads
  as "nothing to find" rather than "nobody has looked".
-->
<script lang="ts">
  import LoadingNote from "$lib/components/LoadingNote.svelte";
  import { onMount, tick } from "svelte";

  import DesktopSummary from "$lib/components/desktop/DesktopSummary.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import InfoTip from "$lib/components/InfoTip.svelte";
  import ModuleIcon from "$lib/components/ModuleIcon.svelte";
  import PageHeader from "$lib/components/PageHeader.svelte";
  import { formatBytes, formatDateTime, formatRemaining } from "$lib/format";
  import { navGroupOf, type NavGroup } from "$lib/categories";
  import { pinnedModules } from "$lib/pinnedModules";
  import { t, tModuleName } from "$lib/i18n";
  import { dashboardStore } from "$lib/stores/dashboard.svelte";
  import { pinnedModulesStore } from "$lib/stores/pinnedModules.svelte";
  import { moduleStore } from "$lib/stores/modules.svelte";
  import { quarantineStore } from "$lib/stores/quarantine.svelte";

  const store = dashboardStore;

  // Run-once mounting, deliberately not reactive: as an effect this subscribed
  // to the store's own `status`, so "ready" was never observable and the
  // reclaimable figure below stayed an em dash.
  onMount(() => {
    void store.load();
  });

  const timer = $derived(store.summary?.timer.active ?? null);
  const drives = $derived(store.summary?.drives ?? []);

  const pinned = $derived(pinnedModules(moduleStore.modules, pinnedModulesStore.ids));
  const unpinned = $derived(moduleStore.modules.filter((m) => !pinnedModulesStore.ids.includes(m.id)));
  let editing = $state(false);

  // Tint per sidebar group, from the sky palette: accent teal, navy, green, sky blue, cream.
  const GROUP_HUE: Record<NavGroup, { h: number; c: number }> = {
    storage: { h: 205, c: 0.09 },
    system: { h: 268, c: 0.08 },
    apps: { h: 152, c: 0.08 },
    network: { h: 232, c: 0.09 },
    power: { h: 80, c: 0.08 },
    other: { h: 265, c: 0.02 },
  };
  function hueStyle(module: { category?: string }): string {
    const { h, c } = GROUP_HUE[navGroupOf(module)];
    return `--tile-h: ${h}; --tile-c: ${c}`;
  }

  // Reordering in edit mode: drag a tile onto another, or Alt+arrows.
  const DRAG_THRESHOLD_PX = 4;
  let grid = $state<HTMLUListElement>();
  let drag = $state<{ id: string; x0: number; y0: number; dx: number; dy: number; active: boolean; over: string | null } | null>(null);

  function startDrag(event: PointerEvent, id: string): void {
    if (event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    drag = { id, x0: event.clientX, y0: event.clientY, dx: 0, dy: 0, active: false, over: null };
  }

  function moveDrag(event: PointerEvent): void {
    if (!drag) return;
    const dx = event.clientX - drag.x0;
    const dy = event.clientY - drag.y0;
    const active = drag.active || Math.hypot(dx, dy) > DRAG_THRESHOLD_PX;
    drag = { ...drag, dx, dy, active, over: active ? tileAt(event.clientX, event.clientY, drag.id) : null };
  }

  function endDrag(): void {
    if (drag?.active && drag.over) pinnedModulesStore.moveTo(drag.id, drag.over);
    drag = null;
  }

  /** The other pinned tile under the pointer, if any. */
  function tileAt(x: number, y: number, skip: string): string | null {
    for (const el of grid?.querySelectorAll<HTMLElement>("[data-pin]") ?? []) {
      const r = el.getBoundingClientRect();
      if (el.dataset.pin !== skip && x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) {
        return el.dataset.pin ?? null;
      }
    }
    return null;
  }

  function onTileKey(event: KeyboardEvent, id: string, index: number): void {
    if (event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      pinnedModulesStore.toggle(id);
      return;
    }
    if (!event.altKey || (event.key !== "ArrowLeft" && event.key !== "ArrowRight")) return;
    event.preventDefault();
    const neighbour = pinned[index + (event.key === "ArrowLeft" ? -1 : 1)];
    if (!neighbour) return;
    pinnedModulesStore.moveTo(id, neighbour.id);
    // Reordering moves the node, which drops focus; put it back.
    void tick().then(() => document.getElementById(`pin-${id}`)?.focus());
  }

  const glass = "rounded-2xl border border-surface-3/60 panel";
  // Section titles and their actions sit on the backdrop too.
  const pill = "rounded-lg border border-surface-3/60 panel px-3 py-1";
  const tileShape = "flex h-full flex-col items-center gap-2 rounded-2xl px-2 pb-3 pt-3.5";
  const tile = `pin-tile ${tileShape}`;
</script>

<div class="mx-auto flex max-w-5xl flex-col gap-6 px-8 py-8">
  <PageHeader title={t("dashboard.title")} info={t("dashboard.subtitle")} />

  {#if store.status === "error"}
    <div class="flex flex-col items-start gap-3 {glass} p-5">
      <p class="text-sm">{t("dashboard.error")}</p>
      {#if store.error}
        <p class="font-mono text-xs text-ink-faint">{store.error}</p>
      {/if}
      <button type="button" class="btn-secondary" onclick={() => store.load()}>
        {t("dashboard.retry")}
      </button>
    </div>
  {/if}

  <!-- One card: the number worth knowing, the one thing worth doing -->
  <section class="flex flex-col gap-5 {glass} p-6">
    <div class="flex flex-wrap items-end justify-between gap-4">
      <div>
        <p class="flex items-center gap-1.5 text-xs uppercase tracking-wider text-ink-faint">
          <span>{t("dashboard.reclaimable")}</span>
          <InfoTip text={t("dashboard.reclaimableNote")} />
        </p>
        <p class="mt-1 text-4xl font-semibold tabular-nums">
          {store.status === "ready" ? formatBytes(store.reclaimable) : "—"}
        </p>
      </div>
      <a href="/cleaner" class="btn-primary">{t("cleaner.scan")}</a>
    </div>

    <div class="flex flex-wrap items-center gap-2 text-xs text-ink-muted">
      {#each drives as drive (drive.root)}
        <a
          href="/treemap"
          class="rounded-xl border border-surface-3/60 bg-surface-2/50 px-3 py-1.5 transition-colors hover:border-accent-soft hover:bg-surface-2/80"
        >
          <span class="font-medium text-ink">{drive.root}</span>
          {formatBytes(drive.freeBytes)} {t("dashboard.free")}
        </a>
      {/each}
      <button
        type="button"
        class="rounded-xl border border-surface-3/60 bg-surface-2/50 px-3 py-1.5 transition-colors hover:border-accent-soft hover:bg-surface-2/80"
        onclick={() => quarantineStore.show()}
      >
        <span class="font-medium text-ink">{t("quarantine.title")}</span>
        {store.summary ? formatBytes(store.summary.quarantine.totalBytes) : "—"} ·
        {t("dashboard.quarantineNote", { count: store.summary?.quarantine.itemCount ?? 0 })}
      </button>
      {#if timer}
        <a
          href="/shutdown-timer"
          class="rounded-xl border border-surface-3/60 bg-surface-2/50 px-3 py-1.5 transition-colors hover:border-accent-soft hover:bg-surface-2/80"
        >
          <span class="font-medium text-ink">{t("dashboard.timer")}</span>
          {formatRemaining(timer.remainingSecs)} · {t("dashboard.timerActive", { when: formatDateTime(timer.target) })}
        </a>
      {/if}
    </div>
  </section>

  <!-- The Desktop page at a glance; each part opens its card -->
  <section class="flex flex-col gap-3" aria-labelledby="dashboard-desktop">
    <h2 id="dashboard-desktop" class="self-start text-lg font-semibold text-ink">
      <a
        href="/desktop"
        class="block {pill} outline-none transition-colors hover:border-accent-soft focus-visible:outline-2 focus-visible:outline-accent"
        >{t("nav.desktop")}</a
      >
    </h2>
    <DesktopSummary />
  </section>

  <!-- Tools the user pinned; the sidebar lists every tool -->
  <section class="flex flex-col gap-3" aria-labelledby="dashboard-pinned">
    <div class="flex items-center justify-between gap-4">
      <h2 id="dashboard-pinned" class="{pill} text-lg font-semibold text-ink">{t("dashboard.pinned")}</h2>
      <button
        type="button"
        class="btn-outline panel gap-1.5"
        aria-pressed={editing}
        onclick={() => {
          editing = !editing;
          drag = null;
        }}
      >
        <Icon name={editing ? "x" : "pencil"} class="size-4" />
        {editing ? t("dashboard.done") : t("dashboard.editPins")}
      </button>
    </div>
    {#if moduleStore.status === "loading" || moduleStore.status === "idle"}
      <LoadingNote text={t("dashboard.loading")} />
    {:else}
      <ul
        bind:this={grid}
        class="grid grid-cols-[repeat(auto-fill,minmax(6.75rem,1fr))] gap-3"
        aria-describedby={editing ? "pin-reorder-hint" : undefined}
      >
        {#each pinned as module, index (module.id)}
          {@const name = tModuleName(module.id, module.name)}
          {@const dragged = drag?.active && drag.id === module.id}
          <li
            class="relative {dragged ? 'z-20' : ''}"
            style:transform={dragged && drag ? `translate(${drag.dx}px, ${drag.dy}px)` : undefined}
          >
            {#if editing}
              <div
                id="pin-{module.id}"
                data-pin={module.id}
                role="button"
                tabindex="0"
                aria-label={name}
                class="{tile} cursor-grab touch-none select-none {dragged
                  ? 'scale-105 cursor-grabbing shadow-2xl'
                  : 'transition-transform'} {drag?.over === module.id ? 'scale-95 ring-2 ring-accent' : ''}"
                style={hueStyle(module)}
                onpointerdown={(event) => startDrag(event, module.id)}
                onpointermove={moveDrag}
                onpointerup={endDrag}
                onpointercancel={() => (drag = null)}
                onkeydown={(event) => onTileKey(event, module.id, index)}
              >
                <span class="pin-glyph grid size-11 place-items-center rounded-xl">
                  <ModuleIcon name={module.icon} class="size-6" />
                </span>
                <span class="line-clamp-2 text-center text-[0.8rem] font-medium leading-tight text-ink">{name}</span>
              </div>
              <button
                type="button"
                class="absolute -right-1.5 -top-1.5 z-10 grid size-6 place-items-center rounded-full border border-surface-3 bg-surface-1 text-ink-muted shadow-md outline-none transition-colors hover:bg-risk-danger hover:text-white focus-visible:outline-2 focus-visible:outline-accent"
                aria-label={t("dashboard.unpin", { name })}
                title={t("dashboard.unpin", { name })}
                onclick={() => pinnedModulesStore.toggle(module.id)}
              >
                <Icon name="x" class="size-3.5" />
              </button>
            {:else}
              <a
                href="/{module.id}"
                class="{tile} outline-none transition-transform hover:-translate-y-0.5 focus-visible:outline-2 focus-visible:outline-accent"
                style={hueStyle(module)}
              >
                <span class="pin-glyph grid size-11 place-items-center rounded-xl">
                  <ModuleIcon name={module.icon} class="size-6" />
                </span>
                <span class="line-clamp-2 text-center text-[0.8rem] font-medium leading-tight text-ink">{name}</span>
              </a>
            {/if}
          </li>
        {/each}
        {#if editing}
          <!-- Tools not pinned yet, as faded tiles: click to pin -->
          {#each unpinned as module (module.id)}
            {@const name = tModuleName(module.id, module.name)}
            <li>
              <button
                type="button"
                class="{tileShape} w-full border-[1.5px] border-dashed border-ink-faint/40 bg-surface-1/25 opacity-70 backdrop-blur-md outline-none transition hover:border-accent hover:opacity-100 focus-visible:opacity-100 focus-visible:outline-2 focus-visible:outline-accent"
                aria-label={t("dashboard.pin", { name })}
                title={t("dashboard.pin", { name })}
                onclick={() => pinnedModulesStore.toggle(module.id)}
              >
                <span class="relative grid size-11 place-items-center rounded-xl bg-surface-2/60 text-ink-muted">
                  <ModuleIcon name={module.icon} class="size-6" />
                  <span class="absolute -bottom-1 -right-1 grid size-4.5 place-items-center rounded-full bg-accent text-on-accent">
                    <Icon name="plus" class="size-3" />
                  </span>
                </span>
                <span class="line-clamp-2 text-center text-[0.8rem] font-medium leading-tight text-ink-muted">{name}</span>
              </button>
            </li>
          {/each}
        {/if}
      </ul>
      {#if editing}
        <p id="pin-reorder-hint" class="self-start {pill} text-xs text-ink-muted">{t("dashboard.reorderHint")}</p>
      {/if}
    {/if}
  </section>
</div>
