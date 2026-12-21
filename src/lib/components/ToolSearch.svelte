<!--
  "Search tools" palette (Ctrl+K). A combobox over the tool list: arrows move,
  Enter opens, Escape closes and focus returns to where it was.
-->
<script lang="ts">
  import { goto } from "$app/navigation";

  import Icon from "$lib/components/Icon.svelte";
  import { focusTrap } from "$lib/focusTrap";
  import { t } from "$lib/i18n";
  import { searchTools, type ToolEntry } from "$lib/toolSearch";

  interface Props {
    entries: ToolEntry[];
    onclose: () => void;
  }

  let { entries, onclose }: Props = $props();

  let query = $state("");
  let activeIndex = $state(0);
  let input = $state<HTMLInputElement>();

  const results = $derived(searchTools(query, entries));

  $effect(() => {
    input?.focus();
  });

  function open(entry: ToolEntry) {
    onclose();
    void goto(entry.href);
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (results.length === 0) return;
      const step = event.key === "ArrowDown" ? 1 : -1;
      activeIndex = (activeIndex + step + results.length) % results.length;
    } else if (event.key === "Enter") {
      event.preventDefault();
      const entry = results[activeIndex];
      if (entry) open(entry);
    }
  }
</script>

<div class="fixed inset-0 z-40 flex justify-center bg-scrim p-6 pt-24">
  <div
    use:focusTrap={{ onescape: onclose, trap: true }}
    class="flex h-fit w-full max-w-lg flex-col overflow-hidden rounded-2xl border border-surface-3 bg-surface-1 shadow-2xl outline-none"
    role="dialog"
    aria-modal="true"
    aria-label={t("search.title")}
    tabindex="-1"
  >
    <div class="flex items-center gap-3 border-b border-surface-3 px-4 py-3">
      <Icon name="search" class="size-5 shrink-0 text-ink-muted" />
      <input
        bind:this={input}
        bind:value={query}
        oninput={() => (activeIndex = 0)}
        {onkeydown}
        type="text"
        role="combobox"
        aria-expanded={results.length > 0}
        aria-controls="tool-search-results"
        aria-autocomplete="list"
        aria-activedescendant={results[activeIndex] ? `tool-search-${results[activeIndex].id}` : undefined}
        aria-label={t("search.title")}
        placeholder={t("search.placeholder")}
        class="min-w-0 flex-1 bg-transparent text-base text-ink outline-none placeholder:text-ink-muted"
      />
      <button
        type="button"
        class="rounded-md p-1 text-ink-muted outline-none hover:bg-surface-2 hover:text-ink focus-visible:outline-2 focus-visible:outline-accent"
        aria-label={t("search.close")}
        onclick={onclose}
      >
        <Icon name="x" class="size-4" />
      </button>
    </div>

    <ul id="tool-search-results" role="listbox" aria-label={t("search.results")} class="max-h-80 overflow-y-auto p-2">
      {#each results as entry, index (entry.id)}
        <!-- Keyboard selection lives on the combobox input (aria-activedescendant). -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <li
          id="tool-search-{entry.id}"
          role="option"
          aria-selected={index === activeIndex}
          class="flex cursor-pointer flex-col rounded-lg px-3 py-2 {index === activeIndex ? 'bg-surface-3' : 'hover:bg-surface-2'}"
          onclick={() => open(entry)}
          onpointermove={() => (activeIndex = index)}
        >
          <span class="text-sm font-medium text-ink">
            {#if entry.parent}<span class="text-ink-muted">{entry.parent} › </span>{/if}{entry.name}
          </span>
          <span class="truncate text-xs text-ink-muted">{entry.description}</span>
        </li>
      {/each}
    </ul>
    <p class="border-t border-surface-3 px-4 py-2 text-xs text-ink-muted" aria-live="polite">
      {#if query.trim() === ""}
        {t("search.hint")}
      {:else if results.length === 0}
        {t("search.none")}
      {:else}
        {t("search.count", { count: results.length })}
      {/if}
    </p>
  </div>
</div>
