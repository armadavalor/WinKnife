<script lang="ts">
  import NotesCard from "$lib/components/desktop/NotesCard.svelte";
  import PageHeader from "$lib/components/PageHeader.svelte";
  import { t } from "$lib/i18n";
</script>

<div class="mx-auto flex max-w-5xl flex-col gap-6 px-8 py-8">
  <PageHeader title={t("module.notes.name")} info={t("module.notes.description")} />
  <NotesCard />
</div>
