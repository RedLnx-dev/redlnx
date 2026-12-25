<!--
  RedLnx - 2026 - Read the manifesto : https://redlnx.dev
  Agpl3 - © Daniele Di Egidio


                   ▄
                   █   ▄
                  █▀  ▄▀
                ▄██▒▄▄█
               ▄███▄▄███▄▄
     ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
       ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
         ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
            ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
           ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
           ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
          ████▀▀▒▒▒▒▒▀██▄
         ██▀▀       ▒▒▒███
        ▀▀              ▀▀█

     "The old world is dying, and the new world struggles to be born: now is the time of monsters."
     A. Gramsci

-->

<script>
  import { onMount } from 'svelte';
  import ColumnResizeHandle from '../atoms/ColumnResizeHandle.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import MotionOverlay from '../motion/MotionOverlay.svelte';
  import { presets } from '../motion/presets.js';
  import {
    t,
    libraryThumbnail,
    libraryThumbnailUrl,
    previewVariantId,
  } from '../lib/library-bridge.js';
  import { scrollStripOnWheel } from '../lib/wheel-scroll.js';

  let {
    items = [],
    index = 0,
    placeholderFor = () => null,
    badge,
    onnavigate,
    onmore,
    loadingMore = false,
  } = $props();

  const WINDOW = 60;
  // The pile's height is the series' first value, in twentieths; the effect lays a handful of
  // sheets per step.
  const STACK_MAX = 20;
  // Effect seconds the landing flash runs for after each change of the pile, then the overlay
  // rests (the shader counts its seconds as t / 0.578).
  const PILE_REST = 2.0 * 0.578;
  const SIZE_KEY = 'redlnx.viewer.filmstrip';
  const SIZE_MIN = 48;
  const SIZE_MAX = 220;
  const SIZE_DEFAULT = 70;

  function storedSize() {
    try {
      const raw = localStorage.getItem(SIZE_KEY);
      if (raw === null || raw.trim() === '') return SIZE_DEFAULT;
      const value = Number(raw);
      return Number.isFinite(value) ? Math.min(SIZE_MAX, Math.max(SIZE_MIN, value)) : SIZE_DEFAULT;
    } catch {
      return SIZE_DEFAULT;
    }
  }

  let thumbRevision = $state(0);
  let activeEl = $state(null);
  let track = $state(null);
  let size = $state(storedSize());
  let extra = $state(0);
  let observer = null;
  const pending = new Set();
  const failed = new Set();
  const observed = new Map();

  const start = $derived(Math.max(0, index - WINDOW));
  const end = $derived(Math.min(items.length, index + WINDOW + 1 + extra));
  const canExtend = $derived(end < items.length);
  const canLoad = $derived(canExtend || Boolean(onmore));
  const visible = $derived(items.slice(start, end).map((item, i) => ({ item, at: start + i })));
  const stacked = $derived(
    items.length > 1
      ? Math.min(STACK_MAX, Math.round(((index + 1) / items.length) * STACK_MAX))
      : 1,
  );
  // A new pile each time the viewer opens: the seed draws every sheet's lot. Then the pile's
  // height and where the photo stands in its collection (the top sheet leans with it); the series
  // carries three values at least.
  const seed = 1 + Math.floor(Math.random() * 999_998);
  const pile = $derived({
    ...presets.xferpile.settings,
    seed,
    values: [Math.max(1, stacked) / STACK_MAX, items.length > 1 ? (index + 1) / items.length : 0.5, 0.5],
  });

  function srcOf(item) {
    void thumbRevision;
    return libraryThumbnailUrl(item.asset_id, previewVariantId(item)) ?? placeholderFor(item) ?? null;
  }

  async function loadThumb(item) {
    const id = item.asset_id;
    const variantId = previewVariantId(item);
    const key = variantId ? `${id}:${variantId}` : String(id ?? '');
    if (!id || srcOf(item) || pending.has(key) || failed.has(key)) return;
    pending.add(key);
    try {
      await libraryThumbnail(id, 'visible', undefined, variantId);
      thumbRevision += 1;
    } catch {
      failed.add(key);
    } finally {
      pending.delete(key);
    }
  }

  function observe(node, item) {
    observed.set(node, item);
    observer?.observe(node);
    return {
      destroy() {
        observer?.unobserve(node);
        observed.delete(node);
      },
    };
  }

  function extendOrLoad() {
    if (canExtend) extra += WINDOW * 2;
    else onmore?.();
  }

  function storeSize(value) {
    size = value;
    try {
      localStorage.setItem(SIZE_KEY, String(Math.round(value)));
    } catch {
      return;
    }
  }

  onMount(() => {
    observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) void loadThumb(observed.get(entry.target));
        }
      },
      { root: track, rootMargin: '0px 200px' },
    );
    for (const node of observed.keys()) observer.observe(node);
    return () => observer.disconnect();
  });

  $effect(() => {
    void index;
    extra = 0;
    activeEl?.scrollIntoView({ inline: 'center', block: 'nearest' });
  });
</script>

<div class="strip" style:--strip-thumb={`${Math.round(size)}px`}>
  <ColumnResizeHandle
    axis="y"
    value={size}
    min={SIZE_MIN}
    max={SIZE_MAX}
    defaultValue={SIZE_DEFAULT}
    label={t('catalog.viewerFilmstripSize')}
    oninput={(value) => (size = value)}
    oncommit={storeSize}
  />

  <div class="strip-body">
    <div class="strip-pile">
      <MotionOverlay effect={presets.xferpile.effectId} settings={pile} until={PILE_REST} restart={stacked} />
    </div>
    <div class="strip-track rail" bind:this={track} onwheel={(event) => scrollStripOnWheel(event, track)}>
      {#each visible as { item, at } (item.variant_id || item.asset_id)}
        <button
          type="button"
          class="strip-thumb"
          class:active={at === index}
          aria-label={item.path}
          aria-current={at === index}
          use:observe={item}
          onclick={() => onnavigate?.(at)}
        >
          {#if srcOf(item)}
            <img src={srcOf(item)} alt="" loading="lazy" draggable="false" />
          {/if}
          {#if at === index}
            <span class="strip-active-el" bind:this={activeEl}></span>
          {/if}
          {@render badge?.(item)}
        </button>
      {/each}

      {#if canLoad}
        <button
          type="button"
          class="strip-more"
          disabled={loadingMore && !canExtend}
          onclick={extendOrLoad}
        >
          {#if loadingMore && !canExtend}
            <Spinner size={14} />
          {:else}
            <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
              <path d="M8 3v10M3 8h10" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
            </svg>
          {/if}
          <span>{t('catalog.viewerLoadMore')}</span>
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .strip {
    display: grid;
    min-width: 0;
    background: var(--bg-elevated);
  }

  .strip-body {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    min-width: 0;
    padding: 0 var(--space-md) var(--space-2xs);
  }

  /* The pile grows with the thumbnails, as the strip does. */
  .strip-pile {
    --pile-step: calc(var(--strip-thumb) / 34);
    position: relative;
    flex: none;
    width: calc(var(--space-xl) * 2.2);
    height: calc(var(--space-xl) + 21 * var(--pile-step));
  }

  .strip-track {
    display: flex;
    flex: 1;
    gap: var(--space-3xs);
    min-width: 0;
    overflow-x: auto;
  }

  .strip-thumb {
    position: relative;
    flex: none;
    width: var(--strip-thumb);
    height: var(--strip-thumb);
    padding: 0;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--media-bg);
    cursor: pointer;
  }

  .strip-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .strip-thumb.active {
    border-color: var(--primary);
  }

  .strip-active-el {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  .strip-more {
    display: inline-flex;
    flex: none;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    width: var(--strip-thumb);
    height: var(--strip-thumb);
    padding: var(--space-3xs);
    border: 1px dashed var(--border-light);
    border-radius: var(--radius-sm);
    background: none;
    color: var(--text-muted);
    font: 700 var(--fs-3xs) / 1.2 var(--mono);
    letter-spacing: var(--track-caps);
    text-align: center;
    text-transform: uppercase;
    cursor: pointer;
  }

  .strip-more:hover:enabled,
  .strip-more:focus-visible {
    color: var(--text-bright);
    border-color: var(--primary);
    border-style: solid;
    outline: none;
  }

  .strip-more:disabled {
    cursor: default;
  }
</style>
