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
  import Spinner from '../atoms/Spinner.svelte';
  import { t } from '../lib/library-bridge.js';

  let {
    zoom,
    src = null,
    alt = '',
    preview = false,
    placeholder = '',
    loading = false,
    errored = false,
    canPrev = false,
    canNext = false,
    onretry,
    onprev,
    onnext,
    children,
  } = $props();
</script>

<div
  class="stage"
  role="presentation"
  class:panning={zoom.panning}
  class:zoomed={zoom.zoomed}
  onwheel={(event) => zoom.wheel(event)}
  ondblclick={(event) => zoom.dblclick(event)}
  onpointerdown={(event) => zoom.pointerdown(event)}
  onpointermove={(event) => zoom.pointermove(event)}
  onpointerup={() => zoom.pointerup()}
  onpointercancel={() => zoom.pointerup()}
>
  {#if src}
    <img {src} {alt} class:preview style:transform={zoom.transform} draggable="false" />
  {:else if !errored}
    <span class="placeholder">{placeholder}</span>
  {/if}

  {#if loading}
    <div class="overlay-spinner"><Spinner /></div>
  {/if}

  {#if errored}
    <div class="load-error">
      <p>{t('catalog.viewerLoadError')}</p>
      <button type="button" class="action" onclick={onretry}>{t('catalog.viewerRetry')}</button>
    </div>
  {/if}

  <button
    type="button"
    class="nav prev"
    aria-label={t('catalog.viewerPrev')}
    disabled={!canPrev}
    onclick={(event) => {
      event.stopPropagation();
      onprev?.();
    }}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M10 3L5 8l5 5" fill="none" stroke="currentColor" stroke-width="1.6" />
    </svg>
  </button>
  <button
    type="button"
    class="nav next"
    aria-label={t('catalog.viewerNext')}
    disabled={!canNext}
    onclick={(event) => {
      event.stopPropagation();
      onnext?.();
    }}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M6 3l5 5-5 5" fill="none" stroke="currentColor" stroke-width="1.6" />
    </svg>
  </button>
  {@render children?.()}
</div>

<style>
  .stage {
    position: relative;
    display: grid;
    /* Pin the single implicit cell to the stage's own (definite) size. Without
       these, the grid's implicit row/column size to `auto` = the img's
       INTRINSIC dimensions, so `height:100%` on the img resolves against its
       own pixel height (e.g. 1440 for a portrait preview) instead of the
       stage — tall verticals then overflow and get clipped by `overflow:hidden`
       (landscapes, only ~960 tall, happened to fit). object-fit:contain never
       kicked in because the img box was already taller than the stage. */
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    place-items: center;
    min-width: 0;
    min-height: 0;
    border-radius: var(--radius-lg);
    corner-shape: squircle;
    overflow: hidden;
    background: var(--bg-input);
    touch-action: none;
  }

  .stage.zoomed {
    cursor: grab;
  }

  .stage.panning {
    cursor: grabbing;
  }

  .stage img {
    width: 100%;
    height: 100%;
    background: var(--bg-elevated);
    object-fit: contain;
    user-select: none;
  }

  .stage img.preview {
    filter: blur(var(--space-3xs));
  }

  .overlay-spinner {
    position: absolute;
    top: var(--space-sm);
    right: var(--space-sm);
    display: grid;
    place-items: center;
    padding: var(--space-2xs);
    border-radius: var(--radius-pill);
    background: var(--modal-scrim);
  }

  .load-error {
    position: absolute;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .action {
    padding: var(--space-2xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    font: 600 var(--fs-2xs) var(--mono);
    text-transform: uppercase;
    cursor: pointer;
  }

  .action:hover {
    color: var(--text-bright);
    border-color: var(--primary);
  }

  .placeholder {
    color: var(--text-muted);
    font: 700 var(--fs-md) var(--mono);
    letter-spacing: var(--track-wide);
  }

  .nav {
    --viewer-nav-size: calc(var(--space-xl) * 1.5);
    --viewer-nav-offset: calc(var(--space-xl) * -0.75);

    position: absolute;
    top: 50%;
    display: grid;
    place-items: center;
    width: var(--viewer-nav-size);
    height: var(--viewer-nav-size);
    margin-top: var(--viewer-nav-offset);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
    color: var(--text);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover),
      opacity var(--dur-fast) var(--ease-out);
  }

  .nav svg {
    width: var(--space-lg);
    height: var(--space-lg);
  }

  .nav.prev {
    left: var(--space-sm);
  }

  .nav.next {
    right: var(--space-sm);
  }

  .nav:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .nav:not(:disabled):hover {
    color: var(--text-bright);
    border-color: var(--primary);
    background: var(--bg-subtle);
  }

  .nav:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
</style>
