<script lang="ts">
  import BrightnessCard from "$lib/components/desktop/BrightnessCard.svelte";
  import PageHeader from "$lib/components/PageHeader.svelte";
  import { t } from "$lib/i18n";
</script>

<div class="mx-auto flex max-w-5xl flex-col gap-6 px-8 py-8">
  <PageHeader title={t("module.monitor-brightness.name")} info={t("module.monitor-brightness.description")} />
  <BrightnessCard />
</div>
