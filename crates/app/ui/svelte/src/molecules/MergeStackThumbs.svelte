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
  // A merge's sources as a small contact strip inside its result: every frame
  // up to five, past that four and the count of the rest. The host sizes the
  // frames with `--merge-thumb-w` and places the strip.
  import { t } from '../lib/i18n.js';
  import { assetThumbnailUrl, requestAssetThumbnails } from '../lib/library/asset-thumbs.svelte.js';

  const MAX_FRAMES = 5;

  let { sources = [], label = '', onopen } = $props();
  const shown = $derived(sources.length > MAX_FRAMES ? sources.slice(0, MAX_FRAMES - 1) : sources);
  const rest = $derived(sources.length - shown.length);
  $effect(() => { if (shown.length) void requestAssetThumbnails(shown); });
</script>

<button
  class="merge-thumbs"
  type="button"
  aria-label={label}
  onpointerdown={(event) => event.stopPropagation()}
  onclick={(event) => { event.stopPropagation(); onopen?.(); }}
>
  {#each shown as source (source.asset_id)}
    <span class="merge-thumb">
      {#if assetThumbnailUrl(source)}<img src={assetThumbnailUrl(source)} alt="" />{/if}
    </span>
  {/each}
  {#if rest > 0}
    <span class="merge-thumb merge-more">{t('catalog.mergeMore', { count: rest })}</span>
  {/if}
</button>

<style>
  .merge-thumbs {
    display: flex;
    gap: var(--space-3xs);
    padding: 0;
    border: 0;
    background: transparent;
    cursor: pointer;
  }
  .merge-thumbs:focus-visible {
    outline: none;
  }
  .merge-thumb {
    display: grid;
    place-items: center;
    width: var(--merge-thumb-w, var(--space-lg));
    aspect-ratio: 3 / 2;
    overflow: hidden;
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    box-shadow: 0 1px var(--space-2xs) var(--overlay-chip-bg-soft);
    transition: border-color var(--dur-fast) var(--ease-hover);
  }
  .merge-thumbs:hover .merge-thumb,
  .merge-thumbs:focus-visible .merge-thumb {
    border-color: var(--primary-border);
  }
  .merge-thumb img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .merge-more {
    color: var(--overlay-chip-text);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    backdrop-filter: blur(var(--cover-backdrop-blur));
  }
</style>
