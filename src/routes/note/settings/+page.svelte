<!--
  How one sticky note looks, in a window beside it. There is no preview here:
  every change shows on the note at once.
-->
<script lang="ts">
  import { noteFonts, noteGet, noteImageSet, noteResize, noteStyle, onNoteStyled } from "$lib/api";
  import { t } from "$lib/i18n";
  import { colorsOf, DEFAULT_STYLE } from "$lib/notes";
  import { theme } from "$lib/stores/theme.svelte";
  import type { Note, NoteStyle } from "$lib/types";
  import { onMount } from "svelte";

  /** Longest side of a stored picture; larger ones are scaled down. */
  const MAX_SIDE = 1920;
  /** Mirrored in `modules/notes.rs`. */
  const SIZES = { font: [8, 72], width: [200, 4000], height: [120, 4000] } as const;

  theme.init();

  let note = $state<Note | null>(null);
  let fonts = $state<string[]>([]);
  let locked = $state(false);
  let failed = $state<"notes.failed" | "notes.look.pictureFailed" | null>(null);

  const colors = $derived(note ? colorsOf(note) : null);
  const size = $derived<[number, number]>(note?.size ?? [280, 260]);

  /** Counts changes made here: an answer from before one is out of date. */
  let changes = 0;
  async function load() {
    const before = changes;
    try {
      const current = await noteGet();
      if (before === changes) note = current;
    } catch {
      failed = "notes.failed";
    }
  }

  /** A slider moves faster than it saves: one save at a time, then the newest. */
  let saving = false;
  let stale = false;
  async function set(change: Partial<NoteStyle>) {
    if (!note) return;
    changes += 1;
    Object.assign(note.style, change);
    stale = true;
    if (saving) return;
    saving = true;
    try {
      while (stale) {
        stale = false;
        await noteStyle($state.snapshot(note.style));
      }
      failed = null;
    } catch {
      failed = "notes.failed";
    } finally {
      saving = false;
    }
  }

  /** A whole number within its limits, or the old value for anything else. */
  function whole(input: HTMLInputElement, [low, high]: readonly [number, number], old: number): number {
    const value = Math.round(input.valueAsNumber);
    const next = Number.isFinite(value) ? Math.min(high, Math.max(low, value)) : old;
    input.value = String(next);
    return next;
  }

  async function resize(side: 0 | 1, input: HTMLInputElement) {
    if (!note) return;
    const limits = [SIZES.width, SIZES.height] as const;
    const next: [number, number] = [...size];
    next[side] = whole(input, limits[side], size[side]);
    if (locked) {
      const [low, high] = limits[1 - side];
      const other = Math.round((size[1 - side] * next[side]) / size[side]);
      next[1 - side] = Math.min(high, Math.max(low, other));
    }
    changes += 1;
    note.size = next;
    await noteResize(...next).catch(() => (failed = "notes.failed"));
  }

  /** The picture as WebP in base64, no larger than a screen needs. */
  async function scaled(file: File): Promise<string> {
    const picture = await createImageBitmap(file);
    const scale = Math.min(1, MAX_SIDE / Math.max(picture.width, picture.height));
    const canvas = new OffscreenCanvas(
      Math.max(1, Math.round(picture.width * scale)),
      Math.max(1, Math.round(picture.height * scale)),
    );
    canvas.getContext("2d")?.drawImage(picture, 0, 0, canvas.width, canvas.height);
    picture.close();
    const blob = await canvas.convertToBlob({ type: "image/webp", quality: 0.85 });
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(String(reader.result).split(",")[1] ?? "");
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(blob);
    });
  }

  async function setPicture(file: File | null) {
    try {
      await noteImageSet(file && (await scaled(file)));
      failed = null;
    } catch {
      failed = "notes.look.pictureFailed";
    }
    await load();
  }

  onMount(() => {
    void load();
    noteFonts().then((names) => (fonts = names), () => {});
    const listening = onNoteStyled((changed) => {
      changes += 1;
      note = changed;
    });
    return () => void listening.then((stop) => stop());
  });

  const row = "flex min-h-9 items-center justify-between gap-4";
  const field = "rounded-lg border border-surface-3 bg-surface-2 px-2 py-1.5 text-sm text-ink";
  const swatch = "h-8 w-12 cursor-pointer rounded-lg border border-surface-3 bg-transparent p-0.5";
</script>

<!-- The note may have been resized or given another paper in the meantime. -->
<svelte:window onfocus={() => void load()} />
<svelte:head><title>{t("notes.look")}</title></svelte:head>

<main class="flex h-screen flex-col gap-3 overflow-y-auto bg-surface-0 p-5 text-sm text-ink">
  <h1 class="sr-only">{t("notes.look")}</h1>
  {#if failed}<p role="alert" class="text-risk-danger">{t(failed)}</p>{/if}

  {#if note && colors}
    {@const style = note.style}
    <label class={row}>
      {t("notes.look.font")}
      <select class="{field} w-52" value={style.font} onchange={(event) => void set({ font: event.currentTarget.value })}>
        <option value="">{t("notes.look.fontDefault")}</option>
        {#if style.font && !fonts.includes(style.font)}<option value={style.font}>{style.font}</option>{/if}
        {#each fonts as font (font)}<option value={font} style:font-family={`"${font}"`}>{font}</option>{/each}
      </select>
    </label>
    <label class={row}>
      {t("notes.look.fontSize")}
      <input
        type="number"
        class="{field} w-20 tabular-nums"
        min={SIZES.font[0]}
        max={SIZES.font[1]}
        value={style.fontSize}
        onchange={(event) => void set({ fontSize: whole(event.currentTarget, SIZES.font, style.fontSize) })}
      />
    </label>
    <label class={row}>
      <span class="shrink-0">{t("notes.look.lineSpacing")}</span>
      <span class="flex items-center gap-3">
        <input
          type="range"
          class="w-36 accent-accent"
          min="100"
          max="250"
          step="5"
          value={style.lineSpacing}
          oninput={(event) => void set({ lineSpacing: event.currentTarget.valueAsNumber })}
        />
        <output class="w-11 text-right tabular-nums text-ink-muted">{style.lineSpacing}%</output>
      </span>
    </label>

    <div class="{row} border-t border-surface-3/60 pt-3">
      <label for="note-ink">{t("notes.look.ink")}</label>
      <span class="flex items-center gap-2">
        {#if style.ink}
          <button type="button" class="btn-ghost" onclick={() => void set({ ink: null })}>{t("notes.look.automatic")}</button>
        {/if}
        <input id="note-ink" type="color" class={swatch} value={colors.ink} oninput={(event) => void set({ ink: event.currentTarget.value })} />
      </span>
    </div>
    <div class={row}>
      <label for="note-color">{t("notes.look.color")}</label>
      <span class="flex items-center gap-2">
        {#if style.color}
          <button type="button" class="btn-ghost" onclick={() => void set({ color: null })}>{t("notes.look.paper")}</button>
        {/if}
        <input id="note-color" type="color" class={swatch} value={colors.paper} oninput={(event) => void set({ color: event.currentTarget.value })} />
      </span>
    </div>
    <label class={row}>
      <span class="shrink-0">{t("notes.look.opacity")}</span>
      <span class="flex items-center gap-3">
        <input
          type="range"
          class="w-36 accent-accent"
          min="10"
          max="100"
          value={style.opacity}
          oninput={(event) => void set({ opacity: event.currentTarget.valueAsNumber })}
        />
        <output class="w-11 text-right tabular-nums text-ink-muted">{style.opacity}%</output>
      </span>
    </label>
    <div class={row} role="group" aria-label={t("notes.look.picture")}>
      <span>{t("notes.look.picture")}</span>
      <span class="flex items-center gap-2">
        {#if note.image}
          <button type="button" class="btn-ghost" onclick={() => void setPicture(null)}>{t("notes.look.pictureRemove")}</button>
        {/if}
        <label class="btn-outline cursor-pointer has-focus-visible:outline-2 has-focus-visible:outline-accent">
          {t(note.image ? "notes.look.pictureChange" : "notes.look.pictureChoose")}
          <input
            type="file"
            class="sr-only"
            accept="image/png,image/jpeg,image/webp,image/gif,image/bmp,image/avif"
            onchange={(event) => {
              const input = event.currentTarget;
              const file = input.files?.[0];
              if (file) void setPicture(file);
              input.value = "";
            }}
          />
        </label>
      </span>
    </div>

    <div class="{row} border-t border-surface-3/60 pt-3" role="group" aria-label={t("notes.look.size")}>
      <span>{t("notes.look.size")}</span>
      <span class="flex items-center gap-2">
        <input
          type="number"
          class="{field} w-20 tabular-nums"
          aria-label={t("notes.look.width")}
          min={SIZES.width[0]}
          max={SIZES.width[1]}
          value={size[0]}
          onchange={(event) => void resize(0, event.currentTarget)}
        />
        <span aria-hidden="true">×</span>
        <input
          type="number"
          class="{field} w-20 tabular-nums"
          aria-label={t("notes.look.height")}
          min={SIZES.height[0]}
          max={SIZES.height[1]}
          value={size[1]}
          onchange={(event) => void resize(1, event.currentTarget)}
        />
      </span>
    </div>
    <label class="{row} justify-end">
      {t("notes.look.lock")}
      <input type="checkbox" class="size-4 accent-accent" bind:checked={locked} />
    </label>

    <div class="mt-auto flex items-center justify-between gap-4 border-t border-surface-3/60 pt-3">
      <p class="text-xs text-ink-muted">{t("notes.look.inherit")}</p>
      <button type="button" class="btn-outline shrink-0" onclick={() => void set(DEFAULT_STYLE)}>{t("notes.look.reset")}</button>
    </div>
  {/if}
</main>
