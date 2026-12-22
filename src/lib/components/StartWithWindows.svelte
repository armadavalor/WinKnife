<script lang="ts">
  import { autostartGet, autostartSet } from "$lib/api";
  import SystemSwitch from "$lib/components/SystemSwitch.svelte";
  import { t } from "$lib/i18n";
</script>

<SystemSwitch
  id="autostart"
  label={t("autostart.label")}
  hint={t("autostart.hint")}
  error={t("autostart.error")}
  read={autostartGet}
  write={autostartSet}
/>
