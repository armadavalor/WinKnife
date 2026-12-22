<!--
  Desktop: live wallpaper, taskbar style, displays, brightness and sticky notes on one page.
  The cards are the same ones /wallpaper, /taskbar-style, /displays,
  /monitor-brightness and /notes show, so the tray and `--module` shortcuts keep working.
-->
<script lang="ts">
  import { onMount, tick } from "svelte";

  import BrightnessCard from "$lib/components/desktop/BrightnessCard.svelte";
  import DisplaysCard from "$lib/components/desktop/DisplaysCard.svelte";
  import NotesCard from "$lib/components/desktop/NotesCard.svelte";
  import TaskbarCard from "$lib/components/desktop/TaskbarCard.svelte";
  import WallpaperCard from "$lib/components/desktop/WallpaperCard.svelte";
  import PageHeader from "$lib/components/PageHeader.svelte";
  import { t } from "$lib/i18n";

  // `/desktop#monitor-brightness` (search, dashboard) lands on that card.
  onMount(() => {
    const id = decodeURIComponent(location.hash.slice(1));
    if (!id) return;
    void tick().then(() => document.getElementById(id)?.scrollIntoView({ block: "start" }));
  });
</script>

<div class="mx-auto flex max-w-5xl flex-col gap-5 px-8 py-8">
  <PageHeader title={t("nav.desktop")} info={t("desktop.subtitle")} />
  <WallpaperCard />
  <TaskbarCard />
  <DisplaysCard />
  <BrightnessCard />
  <NotesCard />
</div>
