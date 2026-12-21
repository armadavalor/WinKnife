<!--
  Disk map: where the space actually went.

  Canvas rather than SVG, because a folder can easily produce four hundred
  rectangles and four hundred DOM nodes that re-layout on every hover is how a
  treemap ends up slower than the scan that built it (module spec 04).

  Two honesty rules the drawing has to keep:

  - A rectangle whose size is not known — a folder the scan could not read, or
    one it never covered — is hatched and labelled, never drawn as if it were
    empty. A silent zero is a lie about where space went.
  - A junction is drawn with a hollow outline and no size, because its bytes
    live somewhere else on the map and counting them twice would make the
    picture add up to more than the disk.
-->
<script lang="ts">
  import { goto } from "$app/navigation";
  import { onMount, untrack } from "svelte";

  import { execute, revealInExplorer, treemapPropose } from "$lib/api";
  import ConfirmDialog from "$lib/components/ConfirmDialog.svelte";
  import ProgressBar from "$lib/components/ProgressBar.svelte";
  import EmptyState from "$lib/components/EmptyState.svelte";
  import PageHeader from "$lib/components/PageHeader.svelte";
  import { formatBytes, formatCount, formatDateTime, truncatePath } from "$lib/format";
  import { t, tReason } from "$lib/i18n";
  import { quarantineStore } from "$lib/stores/quarantine.svelte";
  import { settingsStore } from "$lib/stores/settings.svelte";
  import { theme } from "$lib/stores/theme.svelte";
  import { treemapStore } from "$lib/stores/treemap.svelte";
  import {
    PALETTE_DARK,
    PALETTE_LIGHT,
    legendRows,
    tintOf,
  } from "$lib/treemap/palette";
  import { hitTest, squarify, type Placed } from "$lib/treemap/squarify";
  import type { DriveInfo, TaggedRefusal, TreeChild } from "$lib/types";

  const store = treemapStore;

  /** Canvas strokes and label colours; the canvas cannot read CSS classes. */
  const INK_DARK = {
    folder: "#2a3140",
    link: "#6b7280",
    hatch: "rgba(255,255,255,0.14)",
    focus: "#e8eaf0",
    tag: "#f2c14e",
    label: "rgba(255,255,255,0.95)",
    sublabel: "rgba(255,255,255,0.72)",
    shadow: "rgba(0,0,0,0.55)",
  };

  const INK_LIGHT = {
    folder: "#cfd6e2",
    link: "#8b93a1",
    hatch: "rgba(0,0,0,0.12)",
    focus: "#1f2430",
    tag: "#a86b00",
    label: "rgba(20,24,32,0.94)",
    sublabel: "rgba(20,24,32,0.68)",
    shadow: "rgba(255,255,255,0)",
  };

  /** Gap between blocks, so the map reads as tiles on the night sky. */
  const GAP = 2;
  /** A label is drawn only where this much room exists. */
  const LABEL_MIN_W = 56;
  const LABEL_MIN_H = 20;
  const SUBLABEL_MIN_H = 38;
  /** Rows in the "Biggest here" list. */
  const BIGGEST_ROWS = 8;

  const isLight = $derived(theme.current === "mist");
  const PALETTE = $derived(isLight ? PALETTE_LIGHT : PALETTE_DARK);
  const INK = $derived(isLight ? INK_LIGHT : INK_DARK);

  let canvas = $state<HTMLCanvasElement | null>(null);
  let box = $state<HTMLDivElement | null>(null);
  let width = $state(800);
  let height = $state(520);
  let hovered = $state<TreeChild | null>(null);
  let menu = $state<{ x: number; y: number; child: TreeChild } | null>(null);
  let focused = $state(0);
  let placed: Placed<TreeChild>[] = [];

  // Tagging (C13) is UI state only; Rust re-checks every path before it moves.
  interface Tagged {
    path: string;
    name: string;
    sizeBytes: number;
    modified: string | null;
  }
  let tagged = $state<Tagged[]>([]);
  let confirming = $state(false);
  let sending = $state(false);
  let outcome = $state<{
    moved: number;
    reclaimed: number;
    notMoved: TaggedRefusal[];
  } | null>(null);

  const taggedPaths = $derived(new Set(tagged.map((item) => item.path)));
  const taggedBytes = $derived(
    tagged.reduce((sum, item) => sum + item.sizeBytes, 0),
  );
  const retentionDays = $derived(
    settingsStore.settings?.quarantine.retentionDays ?? 7,
  );

  /** Only plain files: folder tagging is deferred (K-028). */
  function isTaggable(child: TreeChild | undefined | null): child is TreeChild {
    return !!child && !child.isDir && !child.isLink && child.path !== "";
  }

  function toggleTag(child: TreeChild): void {
    menu = null;
    outcome = null;
    tagged = taggedPaths.has(child.path)
      ? tagged.filter((item) => item.path !== child.path)
      : [
          ...tagged,
          {
            path: child.path,
            name: child.name,
            sizeBytes: child.sizeBytes,
            modified: child.modified,
          },
        ];
  }

  function untag(path: string): void {
    tagged = tagged.filter((item) => item.path !== path);
  }

  async function sendTagged(): Promise<void> {
    confirming = false;
    sending = true;
    store.error = null;
    try {
      const proposal = await treemapPropose(
        tagged.map(({ path, sizeBytes, modified }) => ({ path, sizeBytes, modified })),
      );
      const ids = proposal.recommendations.map((rec) => rec.id);
      const report =
        ids.length > 0 ? await execute(proposal.scanId, ids, false) : null;
      const items = report?.items ?? [];
      const notMoved: TaggedRefusal[] = [
        ...proposal.refused,
        ...items.flatMap((item) =>
          item.outcome.status === "skipped"
            ? [{ path: item.path, reason: item.outcome.reason }]
            : item.outcome.status === "failed"
              ? [{ path: item.path, reason: item.outcome.error }]
              : [],
        ),
      ];
      const moved = new Set(
        items
          .filter((item) => item.outcome.status === "succeeded")
          .map((item) => item.path),
      );
      tagged = tagged.filter((item) => !moved.has(item.path));
      outcome = {
        moved: moved.size,
        reclaimed: report?.reclaimedBytes ?? 0,
        notMoved,
      };
      await quarantineStore.reload();
      if (store.level) {
        await store.open(store.level.path);
      }
    } catch (error: unknown) {
      store.error =
        error && typeof error === "object" && "message" in error
          ? String((error as { message: unknown }).message)
          : String(error);
    } finally {
      sending = false;
    }
  }

  // Run-once mounting, deliberately not reactive: as an effect this subscribed
  // to the store's own `status`, which is why the page sat on "Looking for
  // drives…" while the drive list was already loaded.
  onMount(() => {
    void store.loadDrives();
    void settingsStore.load();
  });

  $effect(() => {
    // `untrack` so nothing the subscription touches on the way in can become a
    // dependency of this effect; the teardown is the only reason it is one.
    const listening = untrack(() => store.listen());
    return () => {
      void listening.then((unlisten) => unlisten());
    };
  });

  // Keep the canvas the size of its box, at device pixel density.
  $effect(() => {
    if (!box) {
      return;
    }
    const element = box;
    const observer = new ResizeObserver(() => {
      width = Math.max(320, Math.floor(element.clientWidth));
      height = Math.max(240, Math.floor(element.clientHeight));
    });
    observer.observe(element);
    return () => observer.disconnect();
  });

  // Repaint whenever the level, the size, the selection or the theme changes.
  $effect(() => {
    void PALETTE;
    const level = store.level;
    const w = width;
    const h = height;
    const active = focused;
    const marks = taggedPaths;
    if (!canvas) {
      return;
    }
    paint(canvas, level?.children ?? [], w, h, active, marks);
  });

  function paint(
    target: HTMLCanvasElement,
    children: readonly TreeChild[],
    w: number,
    h: number,
    active: number,
    marks: ReadonlySet<string>,
  ): void {
    const dpr = window.devicePixelRatio || 1;
    target.width = Math.floor(w * dpr);
    target.height = Math.floor(h * dpr);
    target.style.width = `${w}px`;
    target.style.height = `${h}px`;

    const ctx = target.getContext("2d");
    if (!ctx) {
      return;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    placed = squarify(children, (child) => child.sizeBytes, {
      x: 0,
      y: 0,
      w,
      h,
    });

    for (let i = 0; i < placed.length; i += 1) {
      drawCell(ctx, placed[i], i === active, marks.has(placed[i].item.path));
    }
  }

  function drawCell(
    ctx: CanvasRenderingContext2D,
    cell: Placed<TreeChild>,
    isFocused: boolean,
    isTagged: boolean,
  ): void {
    const { item } = cell;
    // Inset by half the gap on every side, so neighbours sit GAP apart.
    const x = cell.x + GAP / 2;
    const y = cell.y + GAP / 2;
    const w = cell.w - GAP;
    const h = cell.h - GAP;
    if (w < 1 || h < 1) {
      return;
    }
    const radius = Math.min(4, w / 4, h / 4);

    if (item.isLink) {
      // Hollow: it exists, it is not counted, and it is not empty either.
      ctx.strokeStyle = INK.link;
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      ctx.roundRect(x + 0.5, y + 0.5, w - 1, h - 1, radius);
      ctx.stroke();
      ctx.setLineDash([]);
    } else {
      const tint = tintOf(item);
      ctx.beginPath();
      ctx.roundRect(x, y, w, h, radius);
      ctx.fillStyle = INK.folder;
      ctx.fill();
      if (tint) {
        // Files in full colour; folders in their biggest category's colour,
        // dimmed, so the two stay apart at a glance.
        ctx.globalAlpha = item.isDir ? 0.62 : 0.92;
        ctx.fillStyle = PALETTE[tint];
        ctx.fill();
        ctx.globalAlpha = 1;
      }
      if (!item.sized) {
        // Hatching says "this number is a floor, not a fact".
        ctx.save();
        ctx.clip();
        ctx.strokeStyle = INK.hatch;
        ctx.lineWidth = 1;
        for (let offset = -h; offset < w; offset += 10) {
          ctx.beginPath();
          ctx.moveTo(x + offset, y + h);
          ctx.lineTo(x + offset + h, y);
          ctx.stroke();
        }
        ctx.restore();
      }
    }

    if (isTagged) {
      ctx.strokeStyle = INK.tag;
      ctx.lineWidth = 3;
      ctx.setLineDash([6, 3]);
      ctx.strokeRect(x + 2, y + 2, w - 4, h - 4);
      ctx.setLineDash([]);
    }

    if (isFocused) {
      ctx.strokeStyle = INK.focus;
      ctx.lineWidth = 2;
      ctx.beginPath();
      ctx.roundRect(x + 1, y + 1, w - 2, h - 2, radius);
      ctx.stroke();
    }

    drawLabel(ctx, item, x, y, w, h);
  }

  /** Name and size, only where they fit; a name that does not fit is cut with an ellipsis. */
  function drawLabel(
    ctx: CanvasRenderingContext2D,
    item: TreeChild,
    x: number,
    y: number,
    w: number,
    h: number,
  ): void {
    if (w < LABEL_MIN_W || h < LABEL_MIN_H) {
      return;
    }
    const room = w - 12;
    ctx.textBaseline = "top";
    ctx.shadowColor = INK.shadow;
    ctx.shadowBlur = 3;
    ctx.font = `${item.isDir ? 600 : 500} 12px ui-sans-serif, system-ui, sans-serif`;
    const name = fit(ctx, item.name, room);
    if (name) {
      ctx.fillStyle = INK.label;
      ctx.fillText(name, x + 6, y + 5);
      if (h >= SUBLABEL_MIN_H) {
        ctx.font = "11px ui-sans-serif, system-ui, sans-serif";
        const size = fit(
          ctx,
          item.isLink
            ? t("treemap.linkShort")
            : item.sized
              ? formatBytes(item.sizeBytes)
              : item.sizeBytes > 0
                ? t("treemap.atLeast", { size: formatBytes(item.sizeBytes) })
                : t("treemap.sizeUnknown"),
          room,
        );
        ctx.fillStyle = INK.sublabel;
        ctx.fillText(size, x + 6, y + 21);
      }
    }
    ctx.shadowBlur = 0;
    ctx.shadowColor = "transparent";
  }

  /** `text` cut to `room` pixels with an ellipsis; empty when not even three letters fit. */
  function fit(ctx: CanvasRenderingContext2D, text: string, room: number): string {
    if (ctx.measureText(text).width <= room) {
      return text;
    }
    let low = 0;
    let high = text.length;
    while (low < high) {
      const mid = Math.ceil((low + high) / 2);
      if (ctx.measureText(`${text.slice(0, mid)}…`).width <= room) {
        low = mid;
      } else {
        high = mid - 1;
      }
    }
    return low >= 3 ? `${text.slice(0, low)}…` : "";
  }

  function cellAt(event: MouseEvent): TreeChild | null {
    if (!canvas) {
      return null;
    }
    const rect = canvas.getBoundingClientRect();
    return (
      hitTest(placed, event.clientX - rect.left, event.clientY - rect.top)
        ?.item ?? null
    );
  }

  function onmove(event: MouseEvent): void {
    hovered = cellAt(event);
  }

  function onleave(): void {
    hovered = null;
  }

  function onclick(event: MouseEvent): void {
    menu = null;
    const child = cellAt(event);
    if (child && child.isDir && !child.isLink && child.path !== "") {
      void store.open(child.path);
      focused = 0;
    }
  }

  function oncontextmenu(event: MouseEvent): void {
    event.preventDefault();
    const child = cellAt(event);
    if (!child || child.path === "") {
      menu = null;
      return;
    }
    const rect = canvas?.getBoundingClientRect();
    menu = {
      x: event.clientX - (rect?.left ?? 0),
      y: event.clientY - (rect?.top ?? 0),
      child,
    };
  }

  /** Arrow keys walk the rectangles; Enter zooms. */
  function onkeydown(event: KeyboardEvent): void {
    const count = store.level?.children.length ?? 0;
    if (count === 0) {
      return;
    }
    if (event.key === "ArrowRight" || event.key === "ArrowDown") {
      event.preventDefault();
      focused = (focused + 1) % count;
    } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
      event.preventDefault();
      focused = (focused - 1 + count) % count;
    } else if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      const child = store.level?.children[focused];
      if (child?.isDir && !child.isLink && child.path !== "") {
        void store.open(child.path);
        focused = 0;
      }
    } else if (event.key === "Backspace") {
      event.preventDefault();
      const crumbs = store.level?.breadcrumb ?? [];
      if (crumbs.length > 1) {
        void store.open(crumbs[crumbs.length - 2]);
        focused = 0;
      }
    } else if (event.key === "t" || event.key === "T") {
      const child = store.level?.children[focused];
      if (isTaggable(child)) {
        event.preventDefault();
        toggleTag(child);
      }
    } else if (event.key === "Escape") {
      menu = null;
    }
  }

  function crumbLabel(path: string, index: number): string {
    if (index === 0) {
      return path;
    }
    const parts = path.split("\\").filter(Boolean);
    return parts[parts.length - 1] ?? path;
  }

  async function reveal(path: string): Promise<void> {
    menu = null;
    try {
      await revealInExplorer(path);
    } catch (error: unknown) {
      store.error =
        error && typeof error === "object" && "message" in error
          ? String((error as { message: unknown }).message)
          : String(error);
    }
  }

  function scanWithCleaner(path: string): void {
    menu = null;
    void goto(`/cleaner?from=${encodeURIComponent(path)}`);
  }

  function findDuplicatesHere(path: string): void {
    menu = null;
    void goto(`/duplicates?root=${encodeURIComponent(path)}`);
  }

  function usedPct(drive: DriveInfo): number {
    return drive.totalBytes === 0
      ? 0
      : Math.round(((drive.totalBytes - drive.freeBytes) / drive.totalBytes) * 100);
  }

  function categoryLabel(category: string): string {
    return t(`treemap.category.${category}` as never);
  }

  let showDetails = $state(false);

  /** The block the side panel describes: the one under the pointer, else the focused one. */
  const inspected = $derived(hovered ?? store.level?.children[focused] ?? null);
  const biggest = $derived(
    (store.level?.children ?? []).filter((c) => c.path !== "").slice(0, BIGGEST_ROWS),
  );
  const biggestMax = $derived(Math.max(1, biggest[0]?.sizeBytes ?? 1));
  const legend = $derived(legendRows(store.level?.categoryBytes ?? []));

  /** The one line worth reading first: where, how much, and what is biggest. */
  const summary = $derived.by(() => {
    const level = store.level;
    if (level) {
      const root = crumbLabel(level.path, level.breadcrumb.length - 1);
      const size = formatBytes(level.totalBytes);
      const top = level.children.find((c) => c.path !== "" && !c.isLink);
      return top
        ? t("treemap.summary", {
            root,
            size,
            name: top.name,
            biggest: formatBytes(top.sizeBytes),
          })
        : t("treemap.summaryPlain", { root, size });
    }
    const drive = store.drive;
    return drive
      ? t("treemap.summaryPlain", {
          root: drive.root,
          size: formatBytes(drive.totalBytes - drive.freeBytes),
        })
      : (store.selected ?? "");
  });

  function openRow(child: TreeChild, index: number): void {
    if (child.isDir && !child.isLink) {
      void store.open(child.path);
      focused = 0;
    } else {
      focused = index;
      canvas?.focus();
    }
  }

  const tile =
    "flex w-44 flex-col gap-1.5 rounded-xl border px-3 py-2 text-left transition-colors disabled:cursor-not-allowed";
  const tileIdle = "border-surface-3 bg-surface-1 hover:border-accent-soft hover:bg-surface-2";
  const tileOn = "border-accent bg-surface-2";
</script>

<div class="mx-auto flex h-full max-w-6xl flex-col gap-4 px-8 py-8">
  <PageHeader title={t("treemap.title")} info={t("treemap.intro")} />

  {#if store.status === "loading" || store.status === "idle"}
    <p class="text-sm text-ink-faint">{t("treemap.loadingDrives")}</p>
  {:else if store.status === "error"}
    <div
      class="flex flex-col items-start gap-3 rounded-2xl border border-surface-3 bg-surface-1 p-5"
    >
      <p class="text-sm">{t("treemap.drivesError")}</p>
      {#if store.error}
        <p class="font-mono text-xs text-ink-faint">{store.error}</p>
      {/if}
      <button
        type="button"
        class="rounded-lg bg-surface-3 px-3 py-1.5 text-sm transition-colors hover:bg-accent-soft"
        onclick={() => store.loadDrives()}
      >
        {t("dashboard.retry")}
      </button>
    </div>
  {:else}
    <!-- What to map: every drive with its fill, a chosen folder, or a new one -->
    <section class="flex flex-wrap gap-2" aria-label={t("treemap.pickerLabel")}>
      {#each store.drives as drive (drive.root)}
        <button
          type="button"
          class="{tile} {store.selected === drive.root ? tileOn : tileIdle}"
          aria-pressed={store.selected === drive.root}
          disabled={store.scanning}
          onclick={() => store.select(drive.root)}
        >
          <span class="flex items-baseline justify-between gap-3">
            <span class="text-sm font-semibold">{drive.root}</span>
            {#if drive.label}
              <span class="min-w-0 truncate text-xs text-ink-faint" title={drive.label}>{drive.label}</span>
            {/if}
          </span>
          <span class="h-1.5 w-full overflow-hidden rounded-full bg-surface-3" aria-hidden="true">
            <span class="block h-full rounded-full bg-accent" style="width:{usedPct(drive)}%"></span>
          </span>
          <span class="text-[0.7rem] text-ink-muted tabular-nums">
            {t("treemap.driveFree", {
              free: formatBytes(drive.freeBytes),
              total: formatBytes(drive.totalBytes),
            })}
          </span>
        </button>
      {/each}
      {#if store.folder}
        <button
          type="button"
          class="{tile} {store.selected === store.folder ? tileOn : tileIdle}"
          aria-pressed={store.selected === store.folder}
          disabled={store.scanning}
          onclick={() => store.folder && store.select(store.folder)}
        >
          <span class="text-sm font-semibold">{crumbLabel(store.folder, 1)}</span>
          <span class="truncate font-mono text-[0.7rem] text-ink-faint" title={store.folder}>
            {truncatePath(store.folder, 32)}
          </span>
        </button>
      {/if}
      <button
        type="button"
        class="{tile} items-center justify-center border-dashed border-surface-3 bg-surface-1 text-sm text-ink-muted hover:border-accent-soft hover:text-ink"
        disabled={store.scanning}
        onclick={() => store.chooseFolder()}
      >
        {t("treemap.chooseFolder")}
      </button>
    </section>

    <!-- Summary first; details on click -->
    <section class="flex flex-col gap-3 rounded-2xl border border-surface-3 bg-surface-1 p-5 shadow-sm">
      <div class="flex flex-wrap items-center gap-3">
        <button
          type="button"
          class="min-w-0 flex-1 text-left"
          aria-expanded={showDetails}
          onclick={() => (showDetails = !showDetails)}
        >
          <span class="block truncate text-lg font-semibold tabular-nums">{summary}</span>
          <span class="text-xs text-ink-faint">
            {showDetails ? t("treemap.hideDetails") : t("treemap.showDetails")}
            {showDetails ? "▴" : "▾"}
          </span>
        </button>
        {#if store.scanning}
          <button
            type="button"
            class="btn-outline px-3! py-1.5!"
            disabled={store.stopping}
            onclick={() => store.stop()}
          >
            {t("treemap.stop")}
          </button>
        {:else if store.selected}
          <button type="button" class="btn-primary px-3! py-1.5!" onclick={() => store.scan()}>
            {store.cached
              ? t("treemap.rescan")
              : store.drive
                ? t("treemap.scan")
                : t("treemap.mapFolder")}
          </button>
        {/if}
      </div>

      {#if store.scanning}
        <div class="flex flex-col gap-1.5" role="status">
          <ProgressBar label={t("treemap.scanning", { count: store.scanned })} />
          <p class="flex flex-wrap items-baseline gap-x-3 text-sm text-ink-muted tabular-nums">
            {t("treemap.progress", {
              count: formatCount(store.scanned),
              size: formatBytes(store.bytesScanned),
            })}
            {#if store.currentPath}
              <span class="min-w-0 truncate font-mono text-xs text-ink-faint">
                {truncatePath(store.currentPath, 70)}
              </span>
            {/if}
          </p>
        </div>
      {/if}

      {#if showDetails}
        <ul class="flex flex-col gap-1 border-t border-surface-3 pt-3 text-xs text-ink-muted">
          {#if store.drive}
            <li>
              {t("treemap.capacity", {
                used: formatBytes(store.drive.totalBytes - store.drive.freeBytes),
                total: formatBytes(store.drive.totalBytes),
                free: formatBytes(store.drive.freeBytes),
              })}
            </li>
          {/if}
          {#if store.cached}
            <li>
              {t("treemap.staleness", {
                when: formatDateTime(store.cached.scannedAt),
                size: formatBytes(store.cached.totalBytes),
                files: formatCount(store.cached.fileCount),
              })}
            </li>
            {#if !store.cached.complete}
              <li>{t("treemap.partial")}</li>
            {/if}
            {#if store.cached.unreadableDirs > 0}
              <li>{t("treemap.unreadable", { count: store.cached.unreadableDirs })}</li>
            {/if}
          {:else}
            <li>{t("treemap.empty")}</li>
          {/if}
          {#if store.links.length > 0}
            <li>{t("treemap.linksNote", { count: store.links.length })}</li>
          {/if}
          {#if store.level && store.level.compressedBelow > 0}
            <li>{t("treemap.compressedNote", { count: store.level.compressedBelow })}</li>
          {/if}
        </ul>
      {/if}
    </section>

    {#if store.error}
      <p class="rounded-lg border border-risk-danger/30 p-3 text-sm text-risk-danger">
        {store.error}
      </p>
    {/if}

    <!-- Breadcrumb -->
    {#if store.level}
      <nav class="flex flex-wrap items-center gap-1 text-sm" aria-label={t("treemap.breadcrumb")}>
        {#if store.level.breadcrumb.length > 1}
          <button
            type="button"
            class="mr-1 rounded-lg border border-surface-3 bg-surface-1 px-2 py-0.5 text-ink-muted transition-colors hover:border-accent-soft hover:text-ink"
            aria-label={t("treemap.up")}
            title={t("treemap.up")}
            onclick={() => {
              const crumbs = store.level?.breadcrumb ?? [];
              void store.open(crumbs[crumbs.length - 2]);
              focused = 0;
            }}
          >
            ↑
          </button>
        {/if}
        {#each store.level.breadcrumb as crumb, index (crumb)}
          {#if index > 0}
            <span class="text-ink-faint">›</span>
          {/if}
          <button
            type="button"
            class="rounded-md px-1.5 py-0.5 transition-colors hover:bg-surface-2 {index ===
            (store.level?.breadcrumb.length ?? 0) - 1
              ? 'font-semibold text-ink'
              : 'text-ink-muted'}"
            onclick={() => store.open(crumb)}
          >
            {crumbLabel(crumb, index)}
          </button>
        {/each}
      </nav>
    {/if}

    <div
      class="grid min-h-96 flex-1 gap-4 {store.level ? 'grid-cols-[minmax(0,1fr)_15rem]' : ''}"
    >
      <!-- The map -->
      <div bind:this={box} class="relative min-h-0">
        {#if !store.level}
          <div
            class="flex h-full flex-col justify-center rounded-2xl border border-surface-3 bg-surface-1"
          >
            <EmptyState message={t("treemap.empty")}>
              {#snippet action()}
                {#if store.selected && !store.scanning}
                  <button
                    type="button"
                    class="btn-primary px-3! py-1.5!"
                    onclick={() => store.scan()}
                  >
                    {store.drive ? t("treemap.scan") : t("treemap.mapFolder")}
                  </button>
                {/if}
              {/snippet}
            </EmptyState>
          </div>
        {:else if store.level.children.length === 0}
          <div
            class="flex h-full items-center justify-center rounded-2xl border border-surface-3 bg-surface-1 p-8"
          >
            <p class="text-sm text-ink-faint">
              {store.level.readable
                ? t("treemap.folderEmpty")
                : t("treemap.folderUnreadable")}
            </p>
          </div>
        {:else}
          <!--
            The canvas is the whole control, so it is the thing that takes focus
            and handles keys. `aria-label` describes the shortcuts, and the
            breadcrumb and the "Biggest here" list stay real buttons — a screen
            reader can navigate the tree there without the map.
          -->
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <canvas
            bind:this={canvas}
            class="absolute inset-0 block rounded-xl outline-none ring-offset-2 ring-offset-surface-0 focus-visible:ring-2 focus-visible:ring-accent"
            tabindex="0"
            aria-label={t("treemap.canvasLabel")}
            onmousemove={onmove}
            onmouseleave={onleave}
            onclick={onclick}
            oncontextmenu={oncontextmenu}
            {onkeydown}
          ></canvas>

          {#if store.zooming}
            <p class="absolute left-3 top-3 rounded bg-surface-1/90 px-2 py-1 text-xs text-ink-muted">
              {t("treemap.opening")}
            </p>
          {/if}

          {#if menu}
            <div
              class="absolute z-20 w-56 rounded-lg border border-surface-3 bg-surface-1 p-1 shadow-2xl"
              style="left: {Math.min(menu.x, width - 232)}px; top: {Math.min(
                menu.y,
                height - 160,
              )}px"
            >
              <p class="truncate px-2 py-1 font-mono text-[0.65rem] text-ink-faint">
                {truncatePath(menu.child.path, 40)}
              </p>
              {#if isTaggable(menu.child)}
                <button
                  type="button"
                  class="w-full rounded px-2 py-1.5 text-left text-xs transition-colors hover:bg-surface-2"
                  onclick={() => menu && toggleTag(menu.child)}
                >
                  {taggedPaths.has(menu.child.path)
                    ? t("treemap.untag")
                    : t("treemap.tag")}
                </button>
              {/if}
              <button
                type="button"
                class="w-full rounded px-2 py-1.5 text-left text-xs transition-colors hover:bg-surface-2"
                onclick={() => reveal(menu?.child.path ?? "")}
              >
                {t("treemap.openInExplorer")}
              </button>
              <button
                type="button"
                class="w-full rounded px-2 py-1.5 text-left text-xs transition-colors hover:bg-surface-2"
                onclick={() => scanWithCleaner(menu?.child.path ?? "")}
              >
                {t("treemap.scanWithCleaner")}
              </button>
              <button
                type="button"
                class="w-full rounded px-2 py-1.5 text-left text-xs transition-colors hover:bg-surface-2"
                onclick={() =>
                  findDuplicatesHere(
                    menu?.child.isDir
                      ? (menu?.child.path ?? "")
                      : (store.level?.path ?? ""),
                  )}
              >
                {t("treemap.findDuplicates")}
              </button>
              <button
                type="button"
                class="w-full rounded px-2 py-1.5 text-left text-xs text-ink-muted transition-colors hover:bg-surface-2"
                onclick={() => (menu = null)}
              >
                {t("action.close")}
              </button>
            </div>
          {/if}
        {/if}
      </div>

      <!-- Side panel: the block in question, then the biggest ones here -->
      {#if store.level}
      <aside
        class="flex min-h-0 flex-col gap-4 overflow-y-auto rounded-2xl border border-surface-3 bg-surface-1 p-4 shadow-sm"
      >
        {#if inspected && inspected.path !== ""}
          {@const tint = tintOf(inspected)}
          <div class="flex flex-col gap-1.5">
            <p class="flex items-center gap-2 text-sm font-semibold">
              <span
                class="inline-block size-2.5 shrink-0 rounded-sm"
                style="background:{tint ? PALETTE[tint] : INK.folder}"
              ></span>
              <span class="truncate" title={inspected.name}>{inspected.name}</span>
            </p>
            <p class="break-all font-mono text-[0.68rem] text-ink-faint">{inspected.path}</p>
            <p class="text-lg font-semibold tabular-nums">
              {#if inspected.isLink}
                <span class="text-sm font-normal text-ink-muted">{t("treemap.linkNote")}</span>
              {:else if inspected.sized}
                {formatBytes(inspected.sizeBytes)}
              {:else if inspected.sizeBytes > 0}
                {t("treemap.atLeast", { size: formatBytes(inspected.sizeBytes) })}
                <span class="block text-xs font-normal text-ink-muted">{t("treemap.floorNote")}</span>
              {:else}
                <span class="text-sm font-normal text-ink-muted">{t("treemap.sizeUnknownLong")}</span>
              {/if}
            </p>
            <p class="text-xs text-ink-muted">
              {#if inspected.isDir && !inspected.isLink}
                {t("treemap.fileCount", { count: formatCount(inspected.fileCount) })}
              {/if}
              {#if tint}
                {inspected.isDir ? " · " : ""}{categoryLabel(tint)}
              {/if}
              {#if taggedPaths.has(inspected.path)}
                · {t("treemap.taggedLabel")}
              {/if}
            </p>
            <div class="mt-1 flex flex-wrap gap-1.5">
              <button
                type="button"
                class="btn-outline px-2.5! py-1! text-xs!"
                onclick={() => inspected && reveal(inspected.path)}
              >
                {t("treemap.openInExplorer")}
              </button>
              {#if isTaggable(inspected)}
                <button
                  type="button"
                  class="btn-outline px-2.5! py-1! text-xs!"
                  onclick={() => isTaggable(inspected) && toggleTag(inspected)}
                >
                  {taggedPaths.has(inspected.path) ? t("treemap.untag") : t("treemap.tag")}
                </button>
              {/if}
            </div>
          </div>
        {:else}
          <p class="text-xs text-ink-faint">{t("treemap.inspectHint")}</p>
        {/if}

        {#if biggest.length > 0}
          <div class="flex flex-col gap-1">
            <h2 class="text-xs uppercase tracking-wider text-ink-faint">{t("treemap.biggest")}</h2>
            <ol class="flex flex-col">
              {#each biggest as child, index (child.path)}
                {@const tint = tintOf(child)}
                <li>
                  <button
                    type="button"
                    class="flex w-full flex-col gap-1 rounded-lg px-2 py-1.5 text-left text-xs transition-colors hover:bg-surface-2"
                    onclick={() => openRow(child, index)}
                    onmouseenter={() => (hovered = child)}
                    onmouseleave={() => (hovered = null)}
                  >
                    <span class="flex items-baseline justify-between gap-2">
                      <span class="truncate">{child.isDir ? `${child.name}\\` : child.name}</span>
                      <span class="shrink-0 tabular-nums text-ink-muted">
                        {child.isLink
                          ? "—"
                          : child.sized
                            ? formatBytes(child.sizeBytes)
                            : t("treemap.atLeast", { size: formatBytes(child.sizeBytes) })}
                      </span>
                    </span>
                    <span class="h-1 w-full overflow-hidden rounded-full bg-surface-3" aria-hidden="true">
                      <span
                        class="block h-full rounded-full"
                        style="width:{Math.max(2, (child.sizeBytes / biggestMax) * 100)}%; background:{tint
                          ? PALETTE[tint]
                          : INK.link}"
                      ></span>
                    </span>
                  </button>
                </li>
              {/each}
            </ol>
          </div>
        {/if}
      </aside>
      {/if}
    </div>

    <!-- Legend: what fills this folder, by type -->
    {#if legend.length > 0}
      <section class="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-xs" aria-label={t("treemap.byType")}>
        <span class="text-ink-faint uppercase tracking-wider">{t("treemap.byType")}</span>
        {#each legend as row (row.category)}
          <span class="flex items-center gap-1.5">
            <span class="inline-block size-2.5 rounded-sm" style="background:{PALETTE[row.category]}"></span>
            <span>{categoryLabel(row.category)}</span>
            <span class="tabular-nums text-ink-muted">{formatBytes(row.bytes)}</span>
          </span>
        {/each}
      </section>
    {/if}

    <!-- Tagged files: review, prune, then one confirmed move to quarantine -->
    <section
      class="flex flex-col gap-3 rounded-2xl border border-surface-3 bg-surface-1 p-4"
      aria-labelledby="tagged-title"
    >
      <div class="flex flex-wrap items-center gap-3">
        <h2 id="tagged-title" class="text-sm font-semibold">
          {t("treemap.taggedTitle", {
            count: tagged.length,
            size: formatBytes(taggedBytes),
          })}
        </h2>
        <p class="text-xs text-ink-faint">{t("treemap.tagHint")}</p>
        {#if tagged.length > 0}
          <div class="ml-auto flex gap-2">
            <button
              type="button"
              class="btn-outline px-3! py-1.5!"
              disabled={sending}
              onclick={() => (tagged = [])}
            >
              {t("treemap.taggedClear")}
            </button>
            <button
              type="button"
              class="btn-primary px-3! py-1.5!"
              disabled={sending || store.scanning}
              onclick={() => (confirming = true)}
            >
              {t("treemap.taggedSend")}
            </button>
          </div>
        {/if}
      </div>

      {#if sending}
        <p class="text-sm text-ink-muted" role="status">{t("treemap.taggedSending")}</p>
      {/if}

      {#if tagged.length === 0}
        <p class="text-xs text-ink-faint">{t("treemap.taggedEmpty")}</p>
      {:else}
        <ul class="flex max-h-56 flex-col gap-1 overflow-y-auto">
          {#each tagged as item (item.path)}
            <li class="flex items-center gap-3 rounded-lg px-2 py-1 text-xs hover:bg-surface-2">
              <span class="min-w-0 flex-1 truncate font-mono" title={item.path}>
                {truncatePath(item.path, 80)}
              </span>
              <span class="text-ink-muted">{formatBytes(item.sizeBytes)}</span>
              <button
                type="button"
                class="rounded px-2 py-0.5 text-ink-muted transition-colors hover:bg-surface-3"
                aria-label={t("treemap.taggedRemove", { name: item.name })}
                disabled={sending}
                onclick={() => untag(item.path)}
              >
                ✕
              </button>
            </li>
          {/each}
        </ul>
      {/if}

      {#if outcome}
        <div class="flex flex-col gap-1 text-xs" role="status">
          <p class="text-ink-muted">
            {t("treemap.taggedDone", {
              count: outcome.moved,
              size: formatBytes(outcome.reclaimed),
            })}
          </p>
          {#if outcome.notMoved.length > 0}
            <p class="font-semibold">{t("treemap.taggedNotMoved")}</p>
            <ul class="flex flex-col gap-1">
              {#each outcome.notMoved as refusal (refusal.path)}
                <li>
                  <span class="font-mono">{truncatePath(refusal.path, 80)}</span>
                  <span class="text-ink-faint">— {tReason(refusal)}</span>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      {/if}
    </section>
  {/if}
</div>

