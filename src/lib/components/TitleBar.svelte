<!--
  The window's own title bar (the native one is turned off): back/forward on
  the left, the current page in the middle, minimize/maximize/close on the
  right. The bar itself drags the window; double-click maximizes. No logo or
  app name here: the sidebar already shows both.
-->
<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";

  import { afterNavigate } from "$app/navigation";
  import { page } from "$app/state";

  import Icon from "$lib/components/Icon.svelte";
  import ModuleIcon from "$lib/components/ModuleIcon.svelte";
  import TitleInfo from "$lib/components/TitleInfo.svelte";
  import { t, tModuleName } from "$lib/i18n";
  import { moduleStore } from "$lib/stores/modules.svelte";
  import { pageInfo } from "$lib/stores/pageInfo.svelte";

  // Our own place in history, since the browser does not say whether forward exists.
  let index = $state(0);
  let length = $state(1);
  afterNavigate((navigation) => {
    if (navigation.type === "enter") return;
    if (navigation.type === "popstate") {
      index = Math.max(0, Math.min(length - 1, index + (navigation.delta ?? 0)));
    } else {
      index += 1;
      length = index + 1;
    }
  });

  let maximized = $state(false);
  onMount(() => {
    const win = getCurrentWindow();
    const sync = () => void win.isMaximized().then((value) => (maximized = value), () => {});
    sync();
    const listening = win.onResized(sync);
    return () => void listening.then((unlisten) => unlisten());
  });

  const current = $derived.by(() => {
    const path = page.url.pathname;
    if (path === "/dashboard") return { name: t("nav.dashboard"), module: "dashboard" };
    if (path === "/desktop") return { name: t("nav.desktop"), icon: "monitor" as const };
    if (path === "/settings") return { name: t("nav.settings"), module: "settings" };
    const found = moduleStore.modules.find((m) => path === `/${m.id}`);
    return found ? { name: tModuleName(found.id, found.name), module: found.icon } : null;
  });

  const navButton =
    "grid size-7 place-items-center rounded-md text-ink-muted outline-none transition-colors hover:enabled:bg-surface-3 hover:enabled:text-ink focus-visible:outline-2 focus-visible:outline-accent disabled:opacity-40";
  const windowButton =
    "grid h-full w-[46px] place-items-center text-ink-muted outline-none transition-colors focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent";
</script>

<header
  class="relative z-30 flex h-8 shrink-0 select-none items-center border-b border-surface-2 bg-surface-1/[var(--sidebar-alpha,70%)] backdrop-blur-xl"
  data-tauri-drag-region
>
  <div class="flex items-center gap-1 pl-2">
    <button type="button" class={navButton} aria-label={t("titlebar.back")} title={t("titlebar.back")} disabled={index === 0} onclick={() => history.back()}>
      <Icon name="arrow-left" class="size-4" />
    </button>
    <button type="button" class={navButton} aria-label={t("titlebar.forward")} title={t("titlebar.forward")} disabled={index >= length - 1} onclick={() => history.forward()}>
      <Icon name="arrow-right" class="size-4" />
    </button>
  </div>

  {#if current}
    <!-- Centred on the window; clicks fall through to the drag region, except on the (i). -->
    <p class="pointer-events-none absolute inset-x-0 mx-auto flex w-fit max-w-[50%] items-center gap-2 text-[0.8rem] font-medium text-ink [&_[role=presentation]]:pointer-events-auto">
      {#if current.icon}
        <Icon name={current.icon} class="size-4 shrink-0 text-ink-muted" />
      {:else if current.module}
        <ModuleIcon name={current.module} class="size-4 shrink-0 text-ink-muted" />
      {/if}
      <TitleInfo title={current.name} info={pageInfo.text ?? undefined} class="truncate" />
    </p>
  {/if}

  <div class="ml-auto flex h-full">
    <button type="button" class="{windowButton} hover:bg-surface-3 hover:text-ink" aria-label={t("titlebar.minimize")} title={t("titlebar.minimize")} onclick={() => void getCurrentWindow().minimize()}>
      <Icon name="minus" class="size-4" />
    </button>
    <button
      type="button"
      class="{windowButton} hover:bg-surface-3 hover:text-ink"
      aria-label={maximized ? t("titlebar.restore") : t("titlebar.maximize")}
      title={maximized ? t("titlebar.restore") : t("titlebar.maximize")}
      onclick={() => void getCurrentWindow().toggleMaximize()}
    >
      <Icon name={maximized ? "copy" : "square"} class="size-3.5" />
    </button>
    <button type="button" class="{windowButton} hover:bg-[#c42b1c] hover:text-white" aria-label={t("titlebar.close")} title={t("titlebar.close")} onclick={() => void getCurrentWindow().close()}>
      <Icon name="x" class="size-4" />
    </button>
  </div>
</header>
