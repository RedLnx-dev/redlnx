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
  import LibraryGradingPicker from './LibraryGradingPicker.svelte';
  import { t } from '../lib/library-bridge.js';
  import { contextTarget } from '../lib/context-menu.svelte.js';

  let {
    item,
    selected = false,
    rejected = false,
    grading = {},
    ongrading,
    src = undefined,
    ontoggle,
    onvisible,
    onpreview,
    onrow,
    contextRows,
  } = $props();
  let root;

  function onKeydown(event) {
    if (event.target !== event.currentTarget) return;
    if (event.key === 'Enter') onpreview?.(item.path);
    else if (event.key === ' ') ontoggle?.(item.path);
    else if (event.key === 'ArrowUp') onrow?.(-1);
    else if (event.key === 'ArrowDown') onrow?.(1);
    else return;
    event.preventDefault();
  }

  onMount(() => {
    const observer = new IntersectionObserver(
      (entries) => {
        if (!entries.some((entry) => entry.isIntersecting)) return;
        observer.disconnect();
        onvisible?.(item.path, () => root?.isConnected === true);
      },
      { root: root?.closest('.import-grid-scroll'), rootMargin: '240px' },
    );
    observer.observe(root);
    return () => observer.disconnect();
  });
</script>

<div
  bind:this={root}
  class="import-thumb"
  class:selected
  class:rejected
  class:duplicate={item.duplicate}
  data-path={item.path}
  role="button"
  tabindex="0"
  aria-label={t('catalog.importTogglePhoto', { name: item.name })}
  aria-pressed={selected}
  onclick={(event) => ontoggle?.(item.path, event)}
  ondblclick={() => onpreview?.(item.path)}
  onkeydown={onKeydown}
  use:contextTarget={() => contextRows?.(item)}
>
  <span class="import-thumb-check" class:selected aria-hidden="true">
    <svg viewBox="0 0 16 16" width="9" height="9">
      <path d="M2 8l4 4 8-8" fill="none" stroke="currentColor" stroke-width="2" />
    </svg>
  </span>
  <button
    type="button"
    class="import-thumb-open"
    aria-label={t('catalog.viewerOpen')}
    onclick={(event) => {
      event.stopPropagation();
      onpreview?.(item.path);
    }}
  >
    <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
      <path
        d="M2 6V2h4M10 2h4v4M14 10v4h-4M6 14H2v-4"
        fill="none"
        stroke="currentColor"
        stroke-width="1.4"
      />
    </svg>
  </button>
  <span class="import-thumb-image">
    {#if src}
      <img {src} alt={item.name} loading="lazy" />
    {:else}
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M4 5h16v14H4zM6 16l4-4 3 3 2-2 3 3" fill="none" stroke="currentColor" />
      </svg>
    {/if}
  </span>
  <span class="import-thumb-meta">
    <span class="import-thumb-name">{item.name}</span>
    {#if rejected}<span class="import-thumb-rejected">{t('catalog.importRejected')}</span>{/if}
    {#if item.duplicate}<span class="import-thumb-duplicate">{t('catalog.importDuplicate')}</span>{/if}
  </span>
  <div class="import-thumb-grading" role="presentation" ondblclick={(event) => event.stopPropagation()}>
    <LibraryGradingPicker kinds={['rating', 'color']} rating={grading.rating ?? 0} color={grading.colorLabel ?? 0} onchange={(change) => ongrading?.(item.path, change)} />
  </div>
</div>

<style>
  .import-thumb-grading {
    position: absolute;
    top: var(--space-3xs);
    right: var(--space-xl);
  }

  .import-thumb {
    position: relative;
    display: block;
    width: 100%;
    height: 100%;
    min-width: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
    color: var(--text);
    text-align: left;
    cursor: pointer;
    overflow: hidden;
  }

  .import-thumb.selected {
    border-color: var(--border-light);
    background: var(--bg-elevated);
  }

  .import-thumb:not(.selected) .import-thumb-image {
    opacity: 0.3;
    filter: grayscale(1);
  }

  .import-thumb:not(.selected) .import-thumb-meta {
    opacity: 0.55;
  }

  .import-thumb:hover {
    border-color: var(--border-light);
  }

  .import-thumb:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .import-thumb.rejected {
    border-color: var(--error);
  }

  .import-thumb.rejected .import-thumb-image {
    opacity: 0.35;
  }

  .import-thumb-open {
    position: absolute;
    top: var(--space-3xs);
    right: var(--space-3xs);
    z-index: 1;
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    color: var(--text);
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-out);
    cursor: pointer;
  }

  .import-thumb:hover .import-thumb-open,
  .import-thumb:focus-within .import-thumb-open {
    opacity: 1;
  }

  .import-thumb-open:hover {
    color: var(--text-bright);
    border-color: var(--primary);
  }

  .import-thumb-open:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .import-thumb-check {
    position: absolute;
    top: var(--space-3xs);
    left: var(--space-3xs);
    z-index: 1;
    display: grid;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-pill);
    background: var(--overlay-chip-bg-soft);
    color: transparent;
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-out);
    pointer-events: none;
  }

  .import-thumb:hover .import-thumb-check,
  .import-thumb:focus-visible .import-thumb-check,
  .import-thumb-check.selected {
    opacity: 1;
  }

  .import-thumb-check.selected {
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
  }

  .import-thumb-image {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--bg-input);
    color: var(--text-muted);
  }

  /* Out of the grid flow: as a grid item, a portrait image took its automatic
     minimum height from its own aspect in WebKitGTK and covered half the card. */
  .import-thumb-image img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .import-thumb-image svg {
    width: var(--space-xl);
    height: var(--space-xl);
  }

  .import-thumb-meta {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    display: flex;
    align-items: baseline;
    gap: var(--space-2xs);
    padding: var(--space-md) var(--space-2xs) var(--space-2xs);
    background: var(--overlay-fade);
    pointer-events: none;
  }

  .import-thumb-name {
    min-width: 0;
    flex: 1;
    overflow: hidden;
    color: var(--overlay-chip-text);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    letter-spacing: var(--track-snug);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .import-thumb-duplicate {
    flex: none;
    color: var(--warning);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }

  .import-thumb-rejected {
    flex: none;
    color: var(--error);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }
</style>
