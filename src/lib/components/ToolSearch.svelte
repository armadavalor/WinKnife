<!--
  Sidebar "Search tools" box (Ctrl+K focuses it). A combobox: typing drops the
  matches right under the box; arrows move, Enter opens, Escape or a click
  elsewhere closes.
-->
<script lang="ts">
  import { goto } from "$app/navigation";

  import Icon from "$lib/components/Icon.svelte";
  import ModuleIcon from "$lib/components/ModuleIcon.svelte";
  import { t } from "$lib/i18n";
  import { searchTools, type ToolEntry } from "$lib/toolSearch";

  interface Props {
    entries: ToolEntry[];
  }

  let { entries }: Props = $props();

  let query = $state("");
  let activeIndex = $state(0);
  let open = $state(false);
  let input = $state<HTMLInputElement>();

  const results = $derived(searchTools(query, entries));
  const showing = $derived(open && query.trim() !== "");

  function choose(entry: ToolEntry) {
    query = "";
    open = false;
    input?.blur();
    void goto(entry.href);
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      open = true;
      if (results.length === 0) return;
      const step = event.key === "ArrowDown" ? 1 : -1;
      activeIndex = (activeIndex + step + results.length) % results.length;
    } else if (event.key === "Enter") {
      event.preventDefault();
      const entry = results[activeIndex];
      if (entry) choose(entry);
    } else if (event.key === "Escape") {
      event.preventDefault();
      if (showing) open = false;
      else {
        query = "";
        input?.blur();
      }
    }
  }

  function onWindowKey(event: KeyboardEvent) {
    if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === "k") {
      event.preventDefault();
      input?.focus();
      input?.select();
    }
  }
</script>

<svelte:window onkeydown={onWindowKey} />

<div class="relative">
  <div
    class="group flex items-center gap-2 rounded-lg border border-surface-3/70 bg-surface-2/40 px-2.5 py-1.5 transition-colors focus-within:border-accent/60 focus-within:bg-surface-1/70 focus-within:ring-2 focus-within:ring-accent/25 hover:border-surface-3"
  >
    <Icon name="search" class="size-3.5 shrink-0 text-ink-faint group-focus-within:text-accent" />
    <input
      bind:this={input}
      bind:value={query}
      oninput={() => {
        activeIndex = 0;
        open = true;
      }}
      onfocus={() => (open = true)}
      onblur={() => (open = false)}
      {onkeydown}
      type="text"
      role="combobox"
      style:outline="none"
      spellcheck="false"
      autocomplete="off"
      aria-expanded={showing}
      aria-controls="tool-search-results"
      aria-autocomplete="list"
      aria-keyshortcuts="Control+K"
      aria-activedescendant={showing && results[activeIndex] ? `tool-search-${results[activeIndex].id}` : undefined}
      aria-label={t("search.title")}
      placeholder={t("search.title")}
      class="min-w-0 flex-1 bg-transparent text-[0.8rem] text-ink outline-none placeholder:text-ink-faint"
    />
    <kbd class="shrink-0 rounded border border-surface-3/70 px-1 font-sans text-[0.65rem] leading-4 text-ink-faint">Ctrl K</kbd>
  </div>

  {#if showing}
    <!-- preventDefault on press keeps focus in the input, so a click lands before blur closes the list. -->
    <div
      class="absolute inset-x-0 top-full z-30 mt-1.5 overflow-hidden rounded-xl border border-surface-3/70 bg-surface-1/85 shadow-2xl backdrop-blur-xl"
      role="presentation"
      onpointerdown={(event) => event.preventDefault()}
    >
      <ul id="tool-search-results" role="listbox" aria-label={t("search.results")} class="max-h-80 overflow-y-auto p-1">
        {#each results as entry, index (entry.id)}
          <!-- Keyboard selection lives on the combobox input (aria-activedescendant). -->
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <li
            id="tool-search-{entry.id}"
            role="option"
            aria-selected={index === activeIndex}
            class="flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5 {index === activeIndex ? 'bg-surface-3 text-ink' : 'text-ink-muted'}"
            onclick={() => choose(entry)}
            onpointermove={() => (activeIndex = index)}
          >
            <ModuleIcon name={entry.icon ?? ""} class="size-4 shrink-0 {index === activeIndex ? 'text-accent' : ''}" />
            <span class="min-w-0 flex-1 truncate text-[0.8rem] font-medium">{entry.name}</span>
            {#if entry.group}
              <span class="max-w-[45%] truncate text-[0.65rem] text-ink-faint">{entry.group}</span>
            {/if}
          </li>
        {/each}
      </ul>
      {#if results.length === 0}
        <p class="px-3 py-2 text-xs text-ink-muted">{t("search.none")}</p>
      {/if}
      <p class="sr-only" aria-live="polite">
        {results.length === 0 ? t("search.none") : t("search.count", { count: results.length })}
      </p>
    </div>
  {/if}
</div>
