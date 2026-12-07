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
  // Filmstrip cell: thumbnail, index (or a virtual copy's name), mark, grading
  // chips. Reports gestures only; the strip decides.
  import { ICONS } from '../../icons.js';
  import GradingGlyph from '../atoms/GradingGlyph.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import MergeStackThumbs from './MergeStackThumbs.svelte';
  import { isFilmstripCopy } from '../lib/filmstrip-scope.js';
  import { t } from '../lib/i18n.js';
  import { colorToken } from '../lib/library/library-grading.js';
  import { isEditablePhoto } from '../lib/library/photo-menu.js';
  import { stackCountKey, stackTitleKey } from '../lib/library/photo-merge.js';

  let {
    asset,
    n,
    stack = 0,
    merge = null,
    expanded = true,
    live = false,
    marked = false,
    thumb = '',
    denoiseLoading = false,
    side = false,
    stacked = false,
    anchor,
    observe,
    onpointerdown,
    onclick,
    oncontextmenu,
    ontogglestack,
    onmerge,
  } = $props();

  const copy = $derived(isFilmstripCopy(asset));
  const usable = $derived(isEditablePhoto(asset));
</script>

<div
  class="selection-cell"
  class:side
  class:stacked
  class:is-variant={copy}
  class:active={live}
  class:marked
  class:unusable={!usable}
  class:folded={stack > 1 && !expanded}
>
  {#if live}
    <span class="selection-anchor" use:anchor></span>
  {/if}
  <button
    class="selection-item"
    type="button"
    disabled={!usable}
    aria-pressed={marked}
    aria-label={asset.path}
    aria-current={live ? 'true' : undefined}
    use:observe={asset}
    {onpointerdown}
    {onclick}
    {oncontextmenu}
  >
    <span class="selection-index" class:is-variant-name={copy}>
      {#if copy}
        <span class="variant-name">{asset.variant_label || t('manualEdit.variants.copySuffix')}</span>
      {:else}
        {n}
      {/if}
    </span>
    <span class="selection-thumb">
      {#if thumb}
        <img src={thumb} alt="" />
      {/if}
      {#if denoiseLoading}
        <span class="selection-thumb-loading"><Spinner size="var(--space-lg)" label={t('manualEdit.denoiseBatch.loading')} /></span>
      {/if}
    </span>
    {#if marked}
      <span class="selection-mark" aria-hidden="true">
        <svg viewBox="0 0 16 16" width="8" height="8">
          <path d="M2 8l4 4 8-8" fill="none" stroke="currentColor" stroke-width="2.4" />
        </svg>
      </span>
    {/if}
    {#if asset.pick || asset.reject || asset.rating || asset.color_label}
      <span class="selection-grade" aria-hidden="true">
        {#if asset.pick || asset.reject}
          <GradingGlyph kind="flag" value={asset.pick ? 1 : -1} size={9} />
        {/if}
        {#if asset.rating}
          <span class="selection-stars">
            <GradingGlyph kind="rating" value={1} size={9} />
            {asset.rating}
          </span>
        {/if}
        {#if asset.color_label}
          <span
            class="selection-swatch"
            style:background={colorToken(asset.color_label)}
          ></span>
        {/if}
      </span>
    {/if}
  </button>
  {#if stack > 1 || merge}
    <span class="selection-tools">
      {#if stack > 1}
        <button
          class="selection-stack"
          type="button"
          aria-expanded={expanded}
          aria-label={t('manualEdit.variants.select')}
          onclick={ontogglestack}
        >
          {stack}
          <span class="stack-chevron" class:open={expanded} aria-hidden="true">{@html ICONS.chevronRight(9)}</span>
        </button>
      {/if}
      {#if merge}
        <button
          class="selection-stack selection-merge"
          type="button"
          aria-label={t(stackTitleKey(merge.role))}
          onclick={onmerge}
        >
          {t(stackCountKey(merge.role), { count: merge.sources.length })}
        </button>
      {/if}
    </span>
  {/if}
  {#if merge?.stacked && merge.sources.length}
    <span class="selection-merge-thumbs">
      <MergeStackThumbs
        sources={merge.sources}
        label={t(stackTitleKey(merge.role))}
        onopen={onmerge}
      />
    </span>
  {/if}
</div>

<style>
  /* One rectangle for every photo, fixed: that is what makes the strip
     countable, and a vertical paying for it in side bands is the price rather
     than the bug. */
  .selection-cell {
    position: relative;
    display: flex;
    flex: 0 0 auto;
    flex-direction: column;
    gap: var(--space-3xs);
    height: 100%;
    aspect-ratio: 5 / 4;
    min-width: 0;
    padding: var(--space-3xs);
    overflow: hidden;
    border: 1px solid transparent;
    border-radius: var(--radius-lg);
    corner-shape: squircle;
    background: var(--bg-subtle);
  }
  .selection-item {
    position: relative;
    display: grid;
    flex: 1 1 auto;
    grid-template-rows: auto minmax(0, 1fr);
    gap: var(--space-3xs);
    min-width: 0;
    min-height: 0;
    padding: 0;
    border: 0;
    background: transparent;
    cursor: pointer;
  }
  /* One column until the dock is dragged wide enough for two whole cells. The
     basis is the cell, not a fraction of the dock, so a second column appears
     because there is room for it and not because the screen is large. */
  .selection-cell.side {
    flex: 0 1 calc(var(--space-xl) * 5);
    height: auto;
    max-width: 100%;
  }
  .selection-cell.side.stacked {
    flex: 1 1 100%;
  }
  /* Hover lights the index rather than the frame: an outline that appears under
     the pointer competes with the two states that must stay readable across the
     whole strip - marked and current. */
  .selection-cell.marked {
    background: var(--border);
  }
  /* Opaque, so the current cell reads the same inside a stack's frame. */
  .selection-cell.active {
    border-color: var(--primary-border);
    background: linear-gradient(var(--primary-bg), var(--primary-bg)), var(--bg-subtle);
  }
  .selection-item:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .selection-anchor {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  /* On the cell, above the picture. Over the photo it had to fight whatever was
     under it - a scrim, a glow, an angle - and none of that made it easier to
     read; here it needs nothing. */
  .selection-index {
    color: var(--text-muted);
    font: 700 var(--tray-index-fs, var(--fs-xs)) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    letter-spacing: var(--track-snug);
    text-align: right;
    padding-inline: var(--space-3xs);
    pointer-events: none;
  }
  .selection-item:hover:not(:disabled) .selection-index {
    color: var(--text-bright);
  }
  .selection-cell.active .selection-index {
    color: var(--primary);
  }
  .selection-cell.marked .selection-index {
    color: var(--text-bright);
  }
  /* The stack and merge controls share the index line, opposite the number:
     on the photo they fought the picture for attention, here they are labels. */
  .selection-tools {
    position: absolute;
    top: var(--space-3xs);
    left: var(--space-3xs);
    z-index: 1;
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    height: var(--tray-index-fs, var(--fs-xs));
    max-width: 60%;
  }
  .selection-cell.marked .selection-tools {
    left: calc(var(--space-3xs) * 3 + var(--space-sm));
  }
  .selection-cell.side .selection-tools {
    height: var(--fs-sm);
  }
  .selection-stack {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    height: min(100%, 1.15rem);
    min-height: 0.95rem;
    padding: 0 var(--space-2xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
  }
  .selection-stack:hover,
  .selection-stack:focus-visible {
    border-color: var(--primary-border);
    color: var(--text-bright);
    outline: none;
  }
  .selection-cell.active .selection-stack {
    border-color: var(--primary-border);
    color: var(--primary);
  }
  /* Points the way the copies go: right to open the stack, back to fold it. */
  .stack-chevron {
    display: inline-flex;
    transition: transform var(--dur-press) var(--ease-out);
  }
  .stack-chevron.open {
    transform: rotate(180deg);
  }
  /* A copy names itself in small capitals under a hook that points back to
     the photo it derives from; the line keeps the index's height, so every
     picture in the strip still starts on the same line. */
  .selection-index.is-variant-name {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-3xs);
    height: var(--tray-index-fs, var(--fs-xs));
    min-width: 0;
    color: var(--text-muted);
    font-size: var(--fs-3xs);
    font-weight: 600;
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .selection-index.is-variant-name::before {
    content: '';
    flex: none;
    width: 0.55em;
    height: 0.5em;
    translate: 0 -0.35em;
    border-bottom: 1px solid currentColor;
    border-left: 1px solid currentColor;
  }
  /* Inside an open stack the copy's own edge is the rule that parts it from
     the photo before it. */
  .selection-cell.stacked.is-variant {
    border-left-color: var(--border-light);
  }
  .variant-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .selection-cell.is-variant.active .selection-index.is-variant-name {
    color: var(--primary);
  }
  /* The dog-ear of a duplicated print: a copy is told from its photo at a
     glance, without a mark on the picture itself. */
  .selection-cell.is-variant::after {
    content: '';
    position: absolute;
    top: 0;
    right: 0;
    width: var(--space-xs);
    height: var(--space-xs);
    background: linear-gradient(225deg, var(--bg) 50%, var(--border-light) 50%);
    pointer-events: none;
  }
  .selection-cell.is-variant.active::after {
    background: linear-gradient(225deg, var(--bg) 50%, var(--primary-border) 50%);
  }
  .selection-cell.is-variant .selection-index {
    padding-right: var(--space-xs);
  }
  /* A merge result carries its sources as a contact strip in the photo's
     corner, sized from the index so it scales with the tray. */
  .selection-merge-thumbs {
    --merge-thumb-w: calc(var(--tray-index-fs, var(--fs-xs)) * 2.2);
    position: absolute;
    right: calc(var(--space-3xs) * 2);
    bottom: calc(var(--space-3xs) * 2);
    z-index: 1;
    display: flex;
  }
  .selection-cell.side .selection-merge-thumbs {
    --merge-thumb-w: calc(var(--fs-sm) * 2.2);
  }
  /* A closed stack keeps its copies behind it: two edges, no icon. */
  .selection-cell.folded {
    box-shadow:
      4px 0 0 -2px var(--border-light),
      7px 0 0 -4px var(--border);
  }
  /* Side docks size the cell from the dock's width, which JS reads as the tray
     "height" and would scale the index against - a number taller than the photo
     under it. There the step is a fixed token. */
  .selection-cell.side .selection-index {
    font-size: var(--fs-sm);
  }
  .selection-cell.side .selection-index.is-variant-name {
    height: var(--fs-sm);
    font-size: var(--fs-3xs);
  }
  .selection-mark {
    position: absolute;
    top: var(--space-3xs);
    left: var(--space-3xs);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: var(--space-sm);
    height: var(--space-sm);
    border-radius: var(--radius-pill);
    background: var(--primary);
    color: var(--bg);
    pointer-events: none;
  }
  .selection-grade {
    position: absolute;
    bottom: var(--space-3xs);
    left: var(--space-3xs);
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    border-radius: var(--radius-pill);
    background: var(--overlay-chip-bg-soft);
    color: var(--overlay-chip-text);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    pointer-events: none;
  }
  .selection-stars {
    display: inline-flex;
    align-items: center;
  }
  .selection-swatch {
    display: block;
    width: 0.45rem;
    height: 0.45rem;
    border-radius: var(--radius-pill);
  }
  .selection-cell.unusable {
    opacity: 0.45;
  }
  .selection-item:disabled {
    cursor: not-allowed;
  }
  .selection-thumb {
    position: relative;
    display: flex;
    align-items: flex-end;
    justify-content: center;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    border-radius: var(--radius);
    corner-shape: squircle;
    background: transparent;
  }
  /* Every photo stands on the same line. Centred, a landscape floated in the
     middle of the cell while the portrait beside it reached the bottom, and the
     strip had no baseline to read along. The letterbox is the cell's own colour,
     so what is left over reads as the cell rather than as black bars. */
  /* The image box hugs the photo, so its rounded corners are the photo's. */
  .selection-thumb img {
    max-width: 100%;
    max-height: 100%;
    border-radius: var(--radius);
    corner-shape: squircle;
  }
  .selection-thumb-loading {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--bg) 35%, transparent);
    pointer-events: none;
  }
</style>
