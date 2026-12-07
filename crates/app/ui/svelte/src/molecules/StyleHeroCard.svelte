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
  import Button from '../atoms/Button.svelte';
  import CoverPlaceholder from '../atoms/CoverPlaceholder.svelte';
  import { openContextMenu } from '../lib/context-menu.svelte.js';
  import { t } from '../lib/styles-bridge.js';

  // The wide card on top of the Styles viewport: the cover, and on it the
  // style's name with its genre or author, and its numbers in a column on the
  // right. A substyle names the style it belongs to, which opens that one.
  // Pointing at the card shows a pencil: rename the style, reposition the cover
  // by dragging it, choose one of the photos it was trained on, or upload
  // another photo. A running training lends it a
  // `backdrop` in place of the cover and its `actions` in the corner.
  let {
    name,
    meta = '',
    cover = null,
    position = '50% 50%',
    credit = '',
    parent = '',
    stats = [],
    backdrop,
    actions,
    badges,
    onparent,
    onrename,
    onchoose,
    onupload,
    onposition,
  } = $props();

  let pane = $state(null);
  let moving = $state(false);
  let draft = $state(null);
  let drag = null;

  function openCoverMenu(event) {
    openContextMenu(event, [
      onrename && { id: 'rename', icon: 'rename', label: t('styles.renameStyle'), onselect: onrename },
      [
        cover && { id: 'reposition', icon: 'relocate', label: t('styles.coverReposition'), onselect: startMoving },
        onchoose && { id: 'choose', icon: 'collection', label: t('styles.coverChoose'), onselect: onchoose },
        { id: 'upload', icon: 'cover', label: t('styles.coverUpload'), onselect: onupload },
      ],
    ]);
  }

  function startMoving() {
    draft = position.split(' ').map((value) => Number.parseFloat(value) || 50);
    moving = true;
  }

  // Dragging the photo moves it under the pointer: object-position runs the
  // other way, and a box's worth of drag spans the whole range.
  function grab(event) {
    pane.setPointerCapture(event.pointerId);
    drag = { x: event.clientX, y: event.clientY, from: [...draft] };
  }

  function pan(event) {
    if (!drag) return;
    const box = pane.getBoundingClientRect();
    const clamp = (value) => Math.min(100, Math.max(0, value));
    draft = [
      clamp(drag.from[0] - ((event.clientX - drag.x) / box.width) * 100),
      clamp(drag.from[1] - ((event.clientY - drag.y) / box.height) * 100),
    ];
  }

  function done() {
    onposition?.(`${Math.round(draft[0])}% ${Math.round(draft[1])}%`);
    moving = false;
    draft = null;
  }
</script>

<section class="style-hero">
  {#if backdrop}
    <span class="style-hero-cover">{@render backdrop()}</span>
  {:else if cover}
    <img
      class="style-hero-cover"
      src={cover}
      alt=""
      draggable="false"
      style:object-position={draft ? `${draft[0]}% ${draft[1]}%` : position}
    />
  {:else}
    <span class="style-hero-cover"><CoverPlaceholder {name} /></span>
  {/if}
  {#if badges}
    <span class="style-hero-badges">{@render badges()}</span>
  {:else if credit}
    <small class="style-hero-credit">{credit}</small>
  {/if}
  {#if actions}
    <span class="style-hero-actions">{@render actions()}</span>
  {:else if moving}
    <div
      class="style-hero-pan"
      role="application"
      aria-label={t('styles.coverReposition')}
      bind:this={pane}
      onpointerdown={grab}
      onpointermove={pan}
      onpointerup={() => (drag = null)}
      onpointercancel={() => (drag = null)}
    ></div>
    <span class="style-hero-done"><Button variant="primary" size="sm" onclick={done}>{t('common.done')}</Button></span>
  {:else if onupload}
    <button type="button" class="style-hero-edit" title={t('styles.setCover')} aria-label={t('styles.setCover')} onclick={openCoverMenu}>
      <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
        <path d="M10.5 2.5 13.5 5.5 5.5 13.5H2.5V10.5Z M9 4 12 7" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" />
      </svg>
    </button>
  {/if}
  <div class="style-hero-body">
    {#if parent}
      <button type="button" class="style-hero-parent" onclick={onparent}>
        <svg viewBox="0 0 16 16" width="11" height="11" aria-hidden="true">
          <path d="M10 3 5 8l5 5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
        {parent}
      </button>
    {/if}
    <h2>{name}</h2>
    {#if meta}<p>{meta}</p>{/if}
  </div>
  {#if stats.length}
    <dl class="style-hero-stats">
      {#each stats as stat, index (stat.key || stat.label || index)}
        <div>
          {#if stat.label}<dt>{stat.label}</dt>{/if}
          <dd>{stat.value}</dd>
        </div>
      {/each}
    </dl>
  {/if}
</section>

<style>
  .style-hero {
    position: relative;
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-lg);
    flex: none;
    min-height: calc(var(--space-xl) * 8);
    overflow: hidden;
    padding: var(--space-lg);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    isolation: isolate;
  }

  .style-hero-cover {
    position: absolute;
    inset: 0;
    z-index: -2;
    display: grid;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .style-hero::after {
    content: '';
    position: absolute;
    inset: 0;
    z-index: -1;
    background: linear-gradient(0deg, var(--modal-scrim), transparent 70%);
    pointer-events: none;
  }

  .style-hero-badges {
    position: absolute;
    top: var(--space-md);
    left: var(--space-lg);
    z-index: 2;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2xs);
  }

  .style-hero-edit {
    position: absolute;
    top: var(--space-md);
    right: var(--space-md);
    display: grid;
    place-items: center;
    width: var(--space-xl);
    height: var(--space-xl);
    padding: 0;
    border: 1px solid var(--border-light);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
    color: var(--text-bright);
    opacity: 0;
    cursor: pointer;
    transition: opacity var(--dur-fade) var(--ease-out);
  }

  .style-hero:hover .style-hero-edit,
  .style-hero-edit:focus-visible {
    opacity: 1;
  }

  .style-hero-credit {
    position: absolute;
    top: var(--space-md);
    left: var(--space-lg);
    color: var(--text-muted);
    font: 600 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
  }

  .style-hero-done,
  .style-hero-actions {
    position: absolute;
    top: var(--space-md);
    right: var(--space-md);
    z-index: 2;
  }

  .style-hero-actions {
    display: flex;
    gap: var(--space-xs);
  }

  /* Over the card's text while repositioning, under the Done button. */
  .style-hero-pan {
    position: absolute;
    inset: 0;
    z-index: 1;
    cursor: grab;
    touch-action: none;
  }

  .style-hero-pan:active {
    cursor: grabbing;
  }

  .style-hero-edit:hover {
    border-color: var(--primary-border);
    color: var(--primary);
  }

  .style-hero-body {
    display: grid;
    gap: var(--space-2xs);
    min-width: 0;
  }

  .style-hero h2 {
    margin: 0;
    overflow: hidden;
    color: var(--text-bright);
    font: 700 calc(var(--fs-xl) * 1.4) / 1.1 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .style-hero p {
    margin: 0;
    color: var(--text);
    font: 600 var(--fs-sm) / 1.3 var(--mono);
  }

  .style-hero-parent {
    display: inline-flex;
    align-items: center;
    justify-self: start;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
    color: var(--text);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    cursor: pointer;
  }

  .style-hero-parent:hover {
    border-color: var(--primary-border);
    color: var(--primary);
  }

  /* The numbers as a spec sheet: label left, value right, one per line. */
  /* On a dark box, so they read on any cover. */
  .style-hero-stats {
    display: grid;
    flex: none;
    gap: var(--space-xs);
    min-width: calc(var(--space-xl) * 7);
    margin: 0;
    padding: var(--space-sm) var(--space-md);
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--bg) 75%, transparent);
  }

  .style-hero-stats div {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-md);
    padding-top: var(--space-xs);
    border-top: 1px solid var(--border-light);
  }

  .style-hero-stats div:first-child {
    padding-top: 0;
    border-top: 0;
  }

  .style-hero-stats dt {
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  /* A value without a label, such as a time left, still sits on the right. */
  .style-hero-stats dd {
    margin: 0 0 0 auto;
    color: var(--text-bright);
    font: 700 var(--fs-lg) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }
</style>
