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
  import { t } from '../lib/library-bridge.js';
  import { ICONS } from '../../icons.js';
  import LibrarySprayMark from './LibrarySprayMark.svelte';
  import LibraryGradingPicker from './LibraryGradingPicker.svelte';
  import MergeStackThumbs from './MergeStackThumbs.svelte';
  import { colorToken } from '../lib/library/library-grading.js';
  import { isEditablePhoto } from '../lib/library/photo-menu.js';
  import { stackCountKey, stackTitleKey } from '../lib/library/photo-merge.js';
  import { contextTarget } from '../lib/context-menu.svelte.js';

  let {
    asset,
    src = null,
    label = '',
    selected = false,
    revealed = false,
    missing = false,
    showBadges = true,
    dimmed = false,
    spraying = false,
    sprayed = null,
    sprayChange = null,
    gradingBusy = false,
    gradingOpen = false,
    contextRows,
    stackCount = 0,
    stackKind = 'hdr',
    stackSources = [],
    stacked = false,
    onstack,
    onactivate,
    onselect,
    ondevelop,
    onopen,
    onspraydown,
    onsprayover,
    ongrade,
    ongradingopen,
  } = $props();

  const marked = $derived(sprayed ?? asset);
  const copyLabel = $derived(
    asset.variant_kind && asset.variant_kind !== 'master'
      ? asset.variant_label || t('manualEdit.variants.copySuffix')
      : '',
  );

  function insideGrading(event) {
    return event.target instanceof Element && Boolean(event.target.closest('.lib-photo-grading'));
  }
</script>

<div
  class="lib-photo-tile"
  class:selected
  class:revealed
  class:cull-dimmed={dimmed}
  class:spraying
  class:spray-marked={Boolean(sprayed)}
  class:grading-open={gradingOpen}
  style:outline-color={sprayed && sprayChange?.kind === 'color'
    ? colorToken(marked.color_label)
    : undefined}
  aria-label={label}
  role="button"
  tabindex="0"
  onclick={(event) => {
    if (insideGrading(event)) return;
    onactivate?.(event);
  }}
  onkeydown={(event) =>
    event.target === event.currentTarget && event.key === 'Enter' && onactivate?.(event)}
  onpointerdown={(event) => {
    if (insideGrading(event)) return;
    onspraydown?.(event);
  }}
  onpointerover={() => onsprayover?.()}
  ondragstart={(event) => event.preventDefault()}
  use:contextTarget={contextRows}
>
  {#if src}
    <img src={src} alt="" loading="lazy" />
  {/if}
  <button
    type="button"
    class="lib-photo-select"
    class:selected
    aria-label={t('catalog.selectionToggle')}
    aria-pressed={selected}
    onclick={(event) => {
      event.stopPropagation();
      onselect?.(event);
    }}
  >
    <svg viewBox="0 0 16 16" width="10" height="10" aria-hidden="true">
      <path d="M2 8l4 4 8-8" fill="none" stroke="currentColor" stroke-width="2" />
    </svg>
  </button>
  {#if stackCount}
    <button type="button" class="lib-photo-stack" aria-label={t(stackTitleKey(stackKind))}
      onpointerdown={(event) => event.stopPropagation()}
      onclick={(event) => { event.stopPropagation(); onstack?.(); }}>{t(stackCountKey(stackKind), { count: stackCount })}</button>
  {/if}
  {#if stacked && stackSources.length}
    <span class="lib-photo-merge-thumbs">
      <MergeStackThumbs
        sources={stackSources}
        label={t(stackTitleKey(stackKind))}
        onopen={onstack}
      />
    </span>
  {/if}
  <div class="lib-photo-actions">
    {#if ondevelop && isEditablePhoto(asset)}
      <button
        type="button"
        class="lib-photo-action"
        aria-label={t('catalog.viewerDevelop')}
        onclick={(event) => {
          event.stopPropagation();
          ondevelop();
        }}
      >
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <path d="M3 13l1-4 7-7 3 3-7 7-4 1z" fill="none" stroke="currentColor" stroke-width="1.4" />
        </svg>
      </button>
    {/if}
    {#if onopen}
      <button
        type="button"
        class="lib-photo-action"
        aria-label={t('catalog.viewerOpen')}
        onclick={(event) => {
          event.stopPropagation();
          onopen();
        }}
      >
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <path d="M2 6V2h4M10 2h4v4M14 10v4h-4M6 14H2v-4" fill="none" stroke="currentColor" stroke-width="1.4" />
        </svg>
      </button>
    {/if}
  </div>
  {#if ongrade}
    <div class="lib-photo-grading">
      <LibraryGradingPicker
        rating={Number(marked.rating || 0)}
        color={Number(marked.color_label || 0)}
        flag={marked.pick ? 1 : marked.reject ? -1 : 0}
        busy={gradingBusy}
        onchange={(change) => ongrade(change)}
        onopenchange={(kind) => ongradingopen?.(Boolean(kind))}
      />
    </div>
  {/if}
  {#if missing}
    <span class="lib-photo-missing">{t('catalog.missingBadge')}</span>
  {/if}
  {#if sprayed}
    <LibrarySprayMark asset={marked} change={sprayChange} />
  {/if}
  {#if copyLabel}
    <span class="lib-photo-variant-name">{copyLabel}</span>
  {/if}
  {#if showBadges && (marked.rating || marked.color_label || asset.developed)}
    <div class="lib-photo-badges">
      {#if asset.developed}
        <span class="lib-photo-developed" role="img" aria-label={t('catalog.developedBadge')} title={t('catalog.developedBadge')}>
          {@html ICONS.sliders(10)}
        </span>
      {/if}
      {#if marked.rating}
        <span class="lib-photo-rating" aria-label={t('catalog.quickRating', { stars: marked.rating })}>
          <svg viewBox="0 0 16 16" width="9" height="9" aria-hidden="true">
            <path d="M8 1l2.1 4.4 4.9.7-3.5 3.4.8 4.8L8 12l-4.3 2.3.8-4.8L1 6.1l4.9-.7z" fill="currentColor" />
          </svg>
          {marked.rating}
        </span>
      {/if}
      {#if marked.color_label}
        <span
          class="lib-photo-color"
          style:background={colorToken(marked.color_label)}
          aria-label={t('catalog.quickColor', { name: marked.color_label })}
        ></span>
      {/if}
    </div>
  {/if}
</div>

<style>
  .lib-photo-stack {
    position: absolute;
    top: var(--space-3xs);
    left: 50%;
    transform: translateX(-50%);
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg-soft);
    color: var(--overlay-chip-text);
    font: inherit;
    font-size: var(--fs-xs);
    white-space: nowrap;
    cursor: pointer;
  }

  .lib-photo-tile {
    position: relative;
    width: 100%;
    height: 100%;
    overflow: hidden;
    border: var(--lib-photo-border, 0 solid transparent);
    border-radius: var(--lib-photo-radius, var(--radius-sm));
    background: var(--lib-photo-bg, var(--border));
    cursor: pointer;
  }

  .lib-photo-tile > img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: var(--lib-photo-fit, cover);
  }

  .lib-photo-tile.selected {
    outline: var(--space-3xs) solid var(--primary);
    outline-offset: calc(-1 * var(--space-3xs));
  }

  /* The photo the library just brought into view: a line in the accent leaves
     the top left corner along both edges, brightening on the way, closes on
     the bottom right one, then fades. With reduced motion it does not draw:
     the whole frame shows at once and fades. */
  @property --lib-photo-reveal-near {
    syntax: '<percentage>';
    inherits: false;
    initial-value: 0%;
  }

  @property --lib-photo-reveal-far {
    syntax: '<percentage>';
    inherits: false;
    initial-value: 0%;
  }

  .lib-photo-tile.revealed::after {
    --lib-photo-reveal-mid: color-mix(in srgb, var(--primary) 45%, transparent);

    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background:
      linear-gradient(90deg, transparent, var(--lib-photo-reveal-mid)) top left / var(--lib-photo-reveal-near) 2px,
      linear-gradient(180deg, transparent, var(--lib-photo-reveal-mid)) top left / 2px var(--lib-photo-reveal-near),
      linear-gradient(180deg, var(--lib-photo-reveal-mid), var(--primary)) top right / 2px var(--lib-photo-reveal-far),
      linear-gradient(90deg, var(--lib-photo-reveal-mid), var(--primary)) bottom left / var(--lib-photo-reveal-far) 2px;
    background-repeat: no-repeat;
    pointer-events: none;
    animation: lib-photo-reveal calc(var(--dur-slow) * 1.25) linear both;
  }

  @keyframes lib-photo-reveal {
    0% {
      --lib-photo-reveal-near: 0%;
      --lib-photo-reveal-far: 0%;
      opacity: 1;
    }
    35% {
      --lib-photo-reveal-near: 100%;
      --lib-photo-reveal-far: 0%;
    }
    70% {
      --lib-photo-reveal-near: 100%;
      --lib-photo-reveal-far: 100%;
      opacity: 1;
    }
    100% {
      --lib-photo-reveal-near: 100%;
      --lib-photo-reveal-far: 100%;
      opacity: 0;
    }
  }

  @keyframes lib-photo-reveal-still {
    0%,
    70% {
      --lib-photo-reveal-near: 100%;
      --lib-photo-reveal-far: 100%;
      opacity: 1;
    }
    100% {
      --lib-photo-reveal-near: 100%;
      --lib-photo-reveal-far: 100%;
      opacity: 0;
    }
  }

  :global(:root[data-motion='off']) .lib-photo-tile.revealed::after {
    animation-name: lib-photo-reveal-still;
  }

  @media (prefers-reduced-motion: reduce) {
    .lib-photo-tile.revealed::after {
      animation-name: lib-photo-reveal-still;
    }
  }

  .lib-photo-tile.cull-dimmed {
    opacity: 0.3;
  }

  .lib-photo-tile.spraying {
    cursor: crosshair;
    user-select: none;
  }

  .lib-photo-tile.spraying > img {
    -webkit-user-drag: none;
  }

  .lib-photo-tile.spray-marked {
    outline: var(--space-3xs) solid var(--primary);
    outline-offset: calc(-1 * var(--space-3xs));
  }

  .lib-photo-tile.spraying .lib-photo-select,
  .lib-photo-tile.spraying .lib-photo-actions,
  .lib-photo-tile.spraying .lib-photo-grading {
    display: none;
  }

  .lib-photo-grading {
    position: absolute;
    right: var(--space-3xs);
    bottom: var(--space-3xs);
    z-index: var(--z-float);
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-out);
    pointer-events: none;
  }

  .lib-photo-tile:hover .lib-photo-grading,
  .lib-photo-tile:focus-within .lib-photo-grading,
  .lib-photo-tile.grading-open .lib-photo-grading {
    opacity: 1;
    pointer-events: auto;
  }

  .lib-photo-tile:hover .lib-photo-missing,
  .lib-photo-tile.grading-open .lib-photo-missing,
  .lib-photo-tile:hover .lib-photo-merge-thumbs,
  .lib-photo-tile.grading-open .lib-photo-merge-thumbs {
    opacity: 0;
    pointer-events: none;
  }

  /* The merge's sources in the corner the grading picker takes on hover. */
  .lib-photo-merge-thumbs {
    --merge-thumb-w: var(--space-xl);
    position: absolute;
    right: var(--space-2xs);
    bottom: var(--space-2xs);
    display: flex;
    transition: opacity var(--dur-fast) var(--ease-out);
  }

  .lib-photo-select {
    position: absolute;
    top: var(--space-3xs);
    left: var(--space-3xs);
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-pill);
    background: var(--overlay-chip-bg-soft);
    color: transparent;
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-out);
    cursor: pointer;
  }

  .lib-photo-tile:hover .lib-photo-select,
  .lib-photo-tile:focus-within .lib-photo-select,
  .lib-photo-select.selected {
    opacity: 1;
  }

  .lib-photo-select:hover {
    color: var(--overlay-chip-text);
  }

  .lib-photo-select.selected {
    border-color: var(--primary);
    background: var(--primary);
    color: var(--text-bright);
  }

  .lib-photo-actions {
    position: absolute;
    top: var(--space-3xs);
    right: var(--space-3xs);
    display: flex;
    gap: var(--space-3xs);
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-out);
  }

  .lib-photo-tile:hover .lib-photo-actions,
  .lib-photo-tile:focus-within .lib-photo-actions {
    opacity: 1;
  }

  .lib-photo-action {
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    cursor: pointer;
  }

  .lib-photo-missing {
    position: absolute;
    right: var(--space-3xs);
    bottom: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--error);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    transition: opacity var(--dur-fast) var(--ease-out);
  }

  .lib-photo-variant-name {
    position: absolute;
    top: var(--space-3xs);
    left: var(--space-3xs);
    max-width: calc(100% - var(--space-md));
    overflow: hidden;
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .lib-photo-badges {
    position: absolute;
    bottom: var(--space-3xs);
    left: var(--space-3xs);
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
  }

  .lib-photo-rating {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    font: 700 var(--fs-2xs) / 1 var(--mono);
  }

  .lib-photo-developed {
    display: inline-flex;
    align-items: center;
    padding: var(--space-3xs);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
  }

  .lib-photo-color {
    width: var(--space-xs);
    height: var(--space-xs);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-pill);
  }
</style>
