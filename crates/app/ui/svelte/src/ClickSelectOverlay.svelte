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
  import { manualEdit } from './lib/store-bridge.js';
  import { viewerPointAt } from './lib/viewer-pick-session.js';
  import { applyClickSelection } from './lib/mask-at-point.js';
  import {
    maskUiState,
    setClickSelect,
    setHoverPreview,
    setMaskWork,
  } from './lib/mask-ui-state.svelte.js';
  import {
    clickHoverPreview,
    clickPrewarm,
  } from '../../features/manual-edit/api.js';
  import { t } from './lib/i18n.js';

  let { image, modeActive = false } = $props();
  let busy = $state(false);
  $effect(() => {
    setMaskWork('click', busy);
    return () => setMaskWork('click', false);
  });
  let failure = $state('');

  const armed = $derived(modeActive && maskUiState.clickSelect);

  // Measured at each event: a zoom, a pan, a resize or a photo of another
  // shape moves the displayed photo. Null outside it.
  function pointOf(event) {
    const point = image ? viewerPointAt(event, image) : null;
    return point ? { x: point.x, y: point.y, positive: true } : null;
  }

  // Hover preview: one request in flight, latest position next. The first
  // hover encodes the embedding the click reuses.
  let hoverInFlight = false;
  let hoverNext = null;
  let shown = false;
  // A leave drops the answer still on its way.
  let hoverTurn = 0;
  // The photo whose hover cannot preview: no click model, one without a
  // cheap first pass, or one the CPU took. Not asked again for it.
  let hoverUnsupported = '';
  let hoverFailures = 0;
  async function hover(event) {
    if (!armed || busy || manualEdit.getState()?.photoPath === hoverUnsupported) return;
    const point = pointOf(event);
    if (!point) return;
    hoverNext = point;
    if (hoverInFlight) return;
    hoverInFlight = true;
    try {
      while (hoverNext && armed && !busy) {
        const next = hoverNext;
        hoverNext = null;
        const turn = hoverTurn;
        const photo = manualEdit.getState()?.photoPath;
        let preview = null;
        let failed = false;
        try {
          preview = await clickHoverPreview(next);
        } catch {
          failed = true;
        }
        // `unsupported` (or null) holds for the photo; errors count only
        // three in a row, so a photo still opening keeps its hover.
        hoverFailures = failed ? hoverFailures + 1 : 0;
        if (preview?.kind === 'unsupported' || (!failed && !preview) || hoverFailures >= 3) {
          hoverUnsupported = photo;
          hoverNext = null;
        }
        if (turn === hoverTurn && armed && !busy && manualEdit.getState()?.photoPath === photo) {
          shown = !!preview?.weights;
          // Typed, so the overlay state does not proxy every weight.
          setHoverPreview(shown ? { ...preview, weights: Uint8Array.from(preview.weights) } : null);
        }
      }
    } finally {
      hoverInFlight = false;
    }
  }
  function hoverOff() {
    hoverTurn += 1;
    hoverFailures = 0;
    hoverNext = null;
    if (shown) setHoverPreview(null);
    shown = false;
  }
  $effect(() => {
    if (!armed) hoverOff();
  });
  // Pre-encode the embedding (the hover's slow pass) when the masks open,
  // once per photo and base; a failure retries at the next opening.
  let prewarmed = '';
  $effect(() => {
    if (!modeActive) return;
    const state = manualEdit.getState();
    const key = JSON.stringify([state?.photoPath, state?.activeVariantId, state?.adjustments?.lens_corrections ?? null]);
    if (!state?.photoPath || key === prewarmed) return;
    prewarmed = key;
    clickPrewarm().catch(() => {
      if (prewarmed === key) prewarmed = '';
    });
  });

  async function select(event) {
    if (!armed || busy) return;
    const point = pointOf(event);
    if (!point) return;
    event.preventDefault();
    hoverOff();
    busy = true;
    failure = '';
    try {
      await applyClickSelection(point, { target: maskUiState.clickTarget, mode: maskUiState.clickMode });
      setClickSelect(false);
    } catch (error) {
      failure = String(error?.message ?? error);
    } finally {
      busy = false;
    }
  }

  function cancel(event) {
    if (!armed || event.key !== 'Escape') return;
    event.preventDefault();
    setClickSelect(false);
    failure = '';
  }
</script>

<svelte:window onkeydown={cancel} />

<div
  class="overlay"
  class:armed
  class:busy
  role="application"
  aria-label={t('manualEdit.masks.clickSelect.label')}
  onpointerdown={select}
  onpointermove={hover}
  onpointerleave={hoverOff}
>
  {#if armed}
    <div class="hint" role="status">
      {t('manualEdit.masks.clickSelect.hint')}
    </div>
  {/if}
  {#if failure}
    <div class="hint failure" role="status">
      {t('manualEdit.masks.clickSelect.failed')} {failure}
    </div>
  {/if}
</div>

<style>
  .overlay {
    position: absolute;
    inset: 0;
    pointer-events: none;
    touch-action: none;
  }
  .overlay.armed {
    pointer-events: auto;
    cursor: crosshair;
  }
  .overlay.busy {
    cursor: progress;
  }
  .hint {
    position: absolute;
    top: var(--space-sm);
    left: 50%;
    padding: var(--space-2xs) var(--space-sm);
    color: var(--text-bright);
    background: var(--bg-elevated);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    font: var(--fs-2xs) / 1.3 var(--mono);
    transform: translateX(-50%);
    pointer-events: none;
  }
  .hint.failure {
    color: var(--error);
    border-color: var(--error);
  }
</style>
