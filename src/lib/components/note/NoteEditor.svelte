<!--
  The text of a sticky note, with a small toolbar beside whatever is selected.
-->
<script lang="ts">
  import type { EditorView } from "@codemirror/view";
  import { onMount } from "svelte";

  import Icon from "$lib/components/Icon.svelte";
  import { t } from "$lib/i18n";
  import { createEditor, format, marksField, target, toggleTask } from "$lib/note-editor";
  import { HIGHLIGHTS, INKS, markOver, SPACINGS, type Mark, type MarkKind } from "$lib/notes";
  import { locale } from "$lib/stores/locale.svelte";
  import type { NoteStyle } from "$lib/types";

  interface Props {
    /** Only read at the start; from then on the text here is the newest. */
    text: string;
    marks: readonly Mark[];
    style: NoteStyle;
    dark: boolean;
    onchange: (text: string, marks: Mark[]) => void;
  }

  let { text, marks, style, dark, onchange }: Props = $props();

  /** Room between the toolbar and the text or the edge. */
  const GAP = 6;
  const BAR_HEIGHT = 36;

  /** Drawn as three lines this far apart. */
  const LINES: Record<string, number> = { tight: 3, normal: 5, wide: 7, wider: 9 };

  let host: HTMLDivElement;
  let view: EditorView | undefined;
  /** Middle and top of the toolbar; null while nothing is selected. */
  let bar = $state<{ middle: number; top: number } | null>(null);
  let choosing = $state<"ink" | "highlight" | "spacing" | null>(null);
  let look = $state<Partial<Record<MarkKind, string | null>>>({});
  let width = $state(0);
  let windowWidth = $state(0);
  let selecting = false;

  const left = $derived(bar && Math.max(GAP, Math.min(bar.middle - width / 2, windowWidth - width - GAP)));
  const palette = $derived(
    [
      ...Object.entries(INKS).map(([name, pair]) => `--ink-${name}:${pair[dark ? 1 : 0]}`),
      ...Object.entries(HIGHLIGHTS).map(([name, pair]) => `--highlight-${name}:${pair[dark ? 1 : 0]}`),
    ].join(";"),
  );

  export function focus() {
    view?.focus();
  }

  export function task() {
    if (!view) return;
    toggleTask(view);
    view.focus();
  }

  /** Above the selection, below it when there is no room, else at the bottom. */
  function placeOf(view: EditorView): typeof bar {
    const { from, to, empty } = view.state.selection.main;
    if (empty || selecting || !document.hasFocus()) return null;
    const area = view.scrollDOM.getBoundingClientRect();
    // No coordinates: that end is scrolled far out of sight.
    const start = view.coordsAtPos(from, 1);
    const end = view.coordsAtPos(to, -1);
    const top = start?.top ?? area.top - 1;
    const bottom = end?.bottom ?? area.bottom + 1;
    if (bottom <= area.top || top >= area.bottom) return null;
    const oneLine = start && end && end.top < start.bottom;
    const middle = oneLine ? (start.left + end.right) / 2 : (area.left + area.right) / 2;
    if (top - BAR_HEIGHT - GAP >= area.top) return { middle, top: top - BAR_HEIGHT - GAP };
    return { middle, top: Math.min(bottom + GAP, innerHeight - BAR_HEIGHT - GAP) };
  }

  function follow() {
    view?.requestMeasure({
      key: follow,
      read: placeOf,
      write(place, view) {
        bar = place;
        if (!place) choosing = null;
        const text = view.state.doc.toString();
        const now = view.state.field(marksField);
        const over = (kind: MarkKind) => {
          const { from, to } = target(view.state, kind);
          return markOver(text, now, from, to, kind);
        };
        if (place) look = { bold: over("bold"), heading: over("heading"), ink: over("ink"), highlight: over("highlight"), spacing: over("spacing") };
      },
    });
  }

  function set(kind: MarkKind, value: string | null) {
    if (!view) return;
    format(view, kind, value);
    choosing = null;
    view.focus();
  }

  function toggle(kind: "bold" | "heading") {
    if (!view) return;
    const { from, to } = target(view.state, kind);
    const on = markOver(view.state.doc.toString(), view.state.field(marksField), from, to, kind) !== null;
    set(kind, on ? null : "on");
  }

  /** Escape goes one step back: from the choices to the toolbar to the text. */
  function onkeydown(event: KeyboardEvent) {
    if (event.key !== "Escape" || !bar || !view) return;
    if (choosing) choosing = null;
    else view.dispatch({ selection: { anchor: view.state.selection.main.head } });
    view.focus();
  }

  onMount(() => {
    view = createEditor({
      parent: host,
      text,
      marks,
      locale: locale.current,
      label: t("notes.text"),
      hint: t("notes.placeholder"),
      onchange,
      onselect: follow,
      onbold: () => toggle("bold"),
    });
    if (document.hasFocus()) view.focus();
    return () => view?.destroy();
  });

  // Another font or size moves the lines.
  $effect(() => {
    void [style.font, style.fontSize, style.lineSpacing];
    follow();
  });

  const button =
    "grid size-7 shrink-0 place-items-center rounded-md outline-none hover:bg-[color-mix(in_srgb,var(--ink)_14%,transparent)] focus-visible:outline-2 focus-visible:outline-[var(--ink)] aria-pressed:bg-[var(--ink)] aria-pressed:text-[var(--paper)]";
</script>

<svelte:window
  bind:innerWidth={windowWidth}
  {onkeydown}
  onfocus={follow}
  onblur={follow}
  onmouseup={() => {
    selecting = false;
    follow();
  }}
/>

{#snippet spacingIcon(gap: number)}
  <svg class="size-4" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" aria-hidden="true">
    <path d="M4 {12 - gap}h16M4 12h16M4 {12 + gap}h16" />
  </svg>
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={host}
  class="min-h-0 flex-1"
  style={palette}
  style:--font={style.font && `"${style.font}"`}
  style:--size="{style.fontSize / 16}rem"
  style:--line={style.lineSpacing / 100}
  onmousedown={(event) => (selecting = event.button === 0)}
></div>

{#if bar}
  <!-- Keeps the focus, and with it the selection, in the text. -->
  <div
    bind:clientWidth={width}
    role="toolbar"
    tabindex="-1"
    aria-label={t("notes.format")}
    class="fixed z-10 flex w-max gap-0.5 rounded-lg border border-[color-mix(in_srgb,var(--ink)_25%,transparent)] bg-[var(--paper)] p-[3px] shadow-lg"
    style={palette}
    style:left="{left}px"
    style:top="{bar.top}px"
    onmousedown={(event) => event.preventDefault()}
  >
    {#if choosing === null}
      <button type="button" class={button} aria-label={t("notes.format.bold")} title="{t('notes.format.bold')} (Ctrl+B)" aria-pressed={!!look.bold} onclick={() => toggle("bold")}>
        <Icon name="bold" class="size-4" />
      </button>
      <button type="button" class={button} aria-label={t("notes.format.heading")} title={t("notes.format.heading")} aria-pressed={!!look.heading} onclick={() => toggle("heading")}>
        <Icon name="heading" class="size-4" />
      </button>
      <button type="button" class={button} aria-label={t("notes.format.ink")} title={t("notes.format.ink")} onclick={() => (choosing = "ink")}>
        <Icon name="baseline" class="size-4" style={look.ink ? `color:var(--ink-${look.ink})` : undefined} />
      </button>
      <button type="button" class={button} aria-label={t("notes.format.highlight")} title={t("notes.format.highlight")} onclick={() => (choosing = "highlight")}>
        <span class="rounded p-0.5" style:background={look.highlight ? `var(--highlight-${look.highlight})` : undefined}><Icon name="highlighter" class="size-4" /></span>
      </button>
      <button type="button" class={button} aria-label={t("notes.format.spacing")} title={t("notes.format.spacing")} onclick={() => (choosing = "spacing")}>
        <Icon name="list-chevrons-up-down" class="size-4" />
      </button>
    {:else}
      <button type="button" class="{button} !w-5" aria-label={t("notes.format.back")} title={t("notes.format.back")} onclick={() => (choosing = null)}>
        <Icon name="chevron-left" class="size-4" />
      </button>
      {#if choosing === "spacing"}
        {#each ["tight", "normal", "wide", "wider"] as const as name (name)}
          {@const value = SPACINGS.find((spacing) => spacing === name) ?? null}
          <button type="button" class={button} aria-label={t(`notes.format.spacing.${name}`)} title={t(`notes.format.spacing.${name}`)} aria-pressed={(look.spacing ?? null) === value} onclick={() => set("spacing", value)}>
            {@render spacingIcon(LINES[name])}
          </button>
        {/each}
      {:else}
        {@const kind = choosing}
        {@const none = t(kind === "ink" ? "notes.format.plain" : "notes.format.noHighlight")}
        <button type="button" class="{button} !w-6" aria-label={none} title={none} onclick={() => set(kind, null)}>
          <span class="size-4 rounded-full border-2 border-[var(--ink)] {kind === 'ink' ? 'bg-[var(--ink)]' : ''}"></span>
        </button>
        {#each Object.keys(kind === "ink" ? INKS : HIGHLIGHTS) as (keyof typeof INKS | keyof typeof HIGHLIGHTS)[] as name (name)}
          <button type="button" class="{button} !w-6" aria-label={t(`notes.format.${name}`)} title={t(`notes.format.${name}`)} aria-pressed={look[kind] === name} onclick={() => set(kind, name)}>
            <span class="size-4 rounded-full" style:background="var(--{kind}-{name})"></span>
          </button>
        {/each}
      {/if}
    {/if}
  </div>
{/if}
