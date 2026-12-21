<!--
  Navigation rail. Purely presentational: it renders whatever manifests it is
  handed, so the module registry in Rust is the single source of truth for what
  the app can do.
-->
<script lang="ts">
  import LoadingNote from "$lib/components/LoadingNote.svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { onMount } from "svelte";

  import { page } from "$app/state";

  import KnifeLogo from "$lib/components/KnifeLogo.svelte";
  import ModuleIcon from "$lib/components/ModuleIcon.svelte";
  import { slide } from "svelte/transition";
  import { DESKTOP_MODULES, groupForNav, navGroupOf } from "$lib/categories";
  import { t, tModuleDescription, tModuleName } from "$lib/i18n";
  import ToolSearch from "$lib/components/ToolSearch.svelte";
  import type { ToolEntry } from "$lib/toolSearch";
  import { elevation } from "$lib/stores/elevation.svelte";
  import { motion } from "$lib/stores/motion.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import type { ModuleManifest } from "$lib/types";

  interface Props {
    /** Modules to list, in registry order. */
    modules: ModuleManifest[];
    /** Whether the registry is still being fetched. */
    loading?: boolean;
    /** Items currently held in quarantine, shown as a badge. */
    quarantineCount?: number;
    /** Called when the quarantine entry is clicked. */
    onopenquarantine?: () => void;
    /** Shown instead of the usual empty note when `modules` is empty. */
    emptyText?: string;
  }

  let {
    modules,
    loading = false,
    quarantineCount = 0,
    onopenquarantine,
    emptyText,
  }: Props = $props();

  let version = $state<string | null>(null);

  onMount(async () => {
    try {
      version = await getVersion();
    } catch {
      version = null;
    }
  });

  function isActive(href: string): boolean {
    return page.url.pathname === href;
  }

  const OPEN_KEY = "winknife.sidebarOpenGroup";

  function readOpen(): string | null {
    try {
      return localStorage.getItem(OPEN_KEY);
    } catch {
      return null;
    }
  }

  // One group open at a time, so Settings never gets pushed off the window.
  let openGroup = $state<string | null>(readOpen());

  const groups = $derived(groupForNav(modules));

  function setOpen(group: string | null) {
    openGroup = group;
    try {
      if (group) localStorage.setItem(OPEN_KEY, group);
      else localStorage.removeItem(OPEN_KEY);
    } catch {
      // Remembering the open group is a convenience; the sidebar works without it.
    }
  }

  // Opening a tool (link, dashboard card, `--module`) expands its group once
  // per route, so collapsing it afterwards sticks.
  let syncedPath: string | null = null;
  $effect(() => {
    const path = page.url.pathname;
    if (path === syncedPath) return;
    const active = modules.find((m) => path === `/${m.id}` && !DESKTOP_MODULES.includes(m.id));
    if (!active) return;
    syncedPath = path;
    setOpen(navGroupOf(active));
  });

  const desktopActive = $derived(
    page.url.pathname === "/desktop" || DESKTOP_MODULES.some((id) => page.url.pathname === `/${id}`),
  );

  let searching = $state(false);
  const searchEntries = $derived<ToolEntry[]>([
    { id: "dashboard", href: "/dashboard", name: t("nav.dashboard"), description: t("dashboard.subtitle") },
    { id: "desktop", href: "/desktop", name: t("nav.desktop"), description: t("desktop.subtitle") },
    ...modules.map((m) => {
      const onDesktop = DESKTOP_MODULES.includes(m.id);
      return {
        id: m.id,
        href: onDesktop ? `/desktop#${m.id}` : `/${m.id}`,
        name: tModuleName(m.id, m.name),
        description: tModuleDescription(m.id, m.description),
        parent: onDesktop ? t("nav.desktop") : undefined,
      };
    }),
    { id: "settings", href: "/settings", name: t("nav.settings"), description: t("search.settingsHint") },
  ]);

  function onWindowKey(event: KeyboardEvent) {
    if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "k") {
      event.preventDefault();
      searching = true;
    }
  }

  /** Instant when animations are off; `slide` otherwise. */
  const reveal = (node: Element) => slide(node, { duration: motion.enabled ? 150 : 0 });

  const linkClass =
    "flex items-center gap-3 rounded-lg px-3 py-2 text-sm transition-colors";
</script>

<svelte:window onkeydown={onWindowKey} />

<nav
  class="flex w-60 shrink-0 flex-col gap-5 overflow-y-auto border-r border-surface-2 bg-surface-1/[var(--sidebar-alpha,70%)] p-4 backdrop-blur-xl"
  aria-label={t("nav.tools")}
>
  <a
    href="/dashboard"
    class="group flex items-center gap-3 rounded-lg px-1 py-1 outline-none focus-visible:outline-2 focus-visible:outline-accent"
    aria-label={t("app.name")}
  >
    <KnifeLogo size={48} {loading} />
    <div class="min-w-0 leading-tight">
      <p class="truncate text-lg font-semibold tracking-tight text-ink">
        {t("app.name")}
      </p>
      {#if version}
        <p class="text-[0.7rem] tabular-nums text-ink-muted">
          {t("status.version", { version })}
        </p>
      {:else}
        <p class="text-[0.7rem] text-ink-muted">{t("app.tagline")}</p>
      {/if}
    </div>
  </a>

  <button
    type="button"
    class="flex w-full items-center gap-2 rounded-lg border border-surface-3 bg-surface-1 px-3 py-2 text-sm text-ink-muted outline-none transition-colors hover:border-accent/50 hover:text-ink focus-visible:outline-2 focus-visible:outline-accent"
    aria-haspopup="dialog"
    aria-keyshortcuts="Control+K"
    onclick={() => (searching = true)}
  >
    <Icon name="search" class="size-4 shrink-0" />
    <span class="flex-1 text-left">{t("search.title")}</span>
    <kbd class="rounded border border-surface-3 px-1.5 py-0.5 font-sans text-[0.7rem] text-ink-muted">Ctrl K</kbd>
  </button>

  <ul class="flex flex-col gap-1">
    <li>
      <a
        href="/dashboard"
        class="{linkClass} {isActive('/dashboard')
          ? 'bg-surface-3 font-medium text-ink shadow-sm'
          : 'text-ink-muted hover:bg-surface-2 hover:text-ink hover:shadow-sm'}"
        aria-current={isActive("/dashboard") ? "page" : undefined}
      >
        <ModuleIcon name="dashboard" />
        {t("nav.dashboard")}
      </a>
    </li>
    <li>
      <a
        href="/desktop"
        class="{linkClass} {desktopActive
          ? 'bg-surface-3 font-medium text-ink shadow-sm'
          : 'text-ink-muted hover:bg-surface-2 hover:text-ink hover:shadow-sm'}"
        aria-current={isActive("/desktop") ? "page" : undefined}
      >
        <Icon name="monitor" />
        {t("nav.desktop")}
      </a>
    </li>
  </ul>

  <div class="flex flex-col gap-2">
    <p class="px-3 text-[0.7rem] font-medium uppercase tracking-wider text-ink-muted">
      {t("nav.tools")}
    </p>

    {#if loading}
      <LoadingNote text={t("dashboard.loading")} class="px-3" />
    {:else if groups.length === 0}
      <p class="px-3 text-sm text-ink-muted">{emptyText ?? t("dashboard.empty")}</p>
    {:else}
      <ul class="flex flex-col gap-1" aria-label={t("nav.categories")}>
        {#each groups as entry (entry.group)}
          {@const isOpen = openGroup === entry.group}
          <li>
            <button
              type="button"
              id="sidebar-group-{entry.group}"
              aria-expanded={isOpen}
              aria-controls="sidebar-tools-{entry.group}"
              data-tools={entry.modules.map((m) => m.id).join(" ")}
              class="flex w-full items-center gap-2 rounded-lg px-3 py-1.5 text-sm font-medium text-ink-muted outline-none transition-colors hover:bg-surface-2 hover:text-ink hover:shadow-sm focus-visible:outline-2 focus-visible:outline-accent"
              onclick={() => setOpen(isOpen ? null : entry.group)}
            >
              <span class="flex-1 text-left">{t(`nav.group.${entry.group}`)}</span>
              <Icon
                name="chevron-right"
                class="size-4 shrink-0 transition-transform {isOpen ? 'rotate-90' : ''}"
              />
            </button>
            {#if isOpen}
              <ul
                class="mt-1 flex flex-col gap-1"
                id="sidebar-tools-{entry.group}"
                transition:reveal
              >
                {#each entry.modules as module (module.id)}
                  {@const href = `/${module.id}`}
                  <li>
                    <a
                      {href}
                      class="{linkClass} {isActive(href)
                        ? 'bg-surface-3 font-medium text-ink shadow-sm'
                        : 'text-ink-muted hover:bg-surface-2 hover:text-ink hover:shadow-sm'}"
                      aria-current={isActive(href) ? "page" : undefined}
                    >
                      <ModuleIcon name={module.icon} />
                      {tModuleName(module.id, module.name)}
                    </a>
                  </li>
                {/each}
              </ul>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  <div class="mt-auto flex flex-col gap-1">
    <a
      href="/settings"
      class="{linkClass} {isActive('/settings')
        ? 'bg-surface-3 font-medium text-ink shadow-sm'
        : 'text-ink-muted hover:bg-surface-2 hover:text-ink hover:shadow-sm'}"
      aria-current={isActive("/settings") ? "page" : undefined}
    >
      <ModuleIcon name="settings" />
      {t("nav.settings")}
    </a>

    <button
      type="button"
      class="{linkClass} w-full text-ink-muted hover:bg-surface-2 hover:text-ink hover:shadow-sm"
      onclick={() => onopenquarantine?.()}
    >
      <ModuleIcon name="shield" />
      <span class="flex-1 text-left">{t("quarantine.open")}</span>
      {#if quarantineCount > 0}
        <span
          class="rounded-md bg-surface-3 px-1.5 py-0.5 text-[0.7rem] tabular-nums text-ink-muted"
        >
          {quarantineCount}
        </span>
      {/if}
    </button>

    {#if elevation.elevated !== null}
      <div class="mt-2 flex flex-col gap-1 border-t border-surface-3 px-3 pt-3">
        <p
          class="flex items-center gap-2 text-sm text-ink"
          title={elevation.elevated ? t("elevation.adminHint") : t("elevation.standardHint")}
          data-testid="elevation-badge"
        >
          <Icon name="shield-check" class="size-4 shrink-0 text-ink-muted" />
          {elevation.elevated ? t("elevation.admin") : t("elevation.standard")}
        </p>
        {#if !elevation.elevated}
          <button
            type="button"
            class="self-start rounded-md pl-6 text-[0.8rem] font-medium text-accent outline-none hover:underline focus-visible:outline-2 focus-visible:outline-accent disabled:opacity-60"
            disabled={elevation.busy}
            onclick={() => void elevation.restart(page.url.pathname)}
          >
            {elevation.busy ? t("elevation.restarting") : t("elevation.restart")}
          </button>
        {/if}
      </div>
    {/if}
  </div>
</nav>

{#if searching}
  <ToolSearch entries={searchEntries} onclose={() => (searching = false)} />
{/if}
