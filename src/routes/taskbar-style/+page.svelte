<script lang="ts">
  import TaskbarCard from "$lib/components/desktop/TaskbarCard.svelte";
  import PageHeader from "$lib/components/PageHeader.svelte";
  import StartWithWindows from "$lib/components/StartWithWindows.svelte";
  import { t } from "$lib/i18n";
</script>

<div class="mx-auto flex max-w-5xl flex-col gap-6 px-8 py-8">
  <PageHeader title={t("module.taskbar-style.name")} info={t("module.taskbar-style.description")} />
  <TaskbarCard />
  <div class="rounded-2xl border border-surface-3 bg-surface-1 p-5 shadow-sm"><StartWithWindows /></div>
</div>
