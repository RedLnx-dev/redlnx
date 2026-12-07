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
  import { onDestroy } from 'svelte';
  import { beginDevelopDrag, endDevelopDrag } from '../lib/develop-drag.js';
  import { manualEdit } from '../lib/store-bridge.js';
  import { t } from '../lib/i18n.js';

  let { value = 0, onchange, onauto, autoBusy = false, autoTitle = null } = $props();

  const MIN = -45;
  const MAX = 45;
  const PX_PER_DEGREE = 6;
  const SLOW_GAIN = 0.3;
  const FAST_GAIN = 3;
  const SPEED_TO_GAIN = 2.4;
  const KEY_STEP = 0.1;
  const KEY_STEP_COARSE = 1;

  let track;
  let dragging = $state(false);
  let last = null;
  let pointerId = null;

  const shown = $derived(clamp(Number(value) || 0));

  function clamp(v) {
    return Math.max(MIN, Math.min(MAX, v));
  }
  function emit(next) {
    const rounded = Math.round(clamp(next) * 10) / 10;
    if (rounded !== shown) onchange?.(rounded);
  }
  function gainFor(pixels, millis) {
    const speed = millis > 0 ? Math.abs(pixels) / millis : 0;
    return Math.min(FAST_GAIN, SLOW_GAIN + speed * SPEED_TO_GAIN);
  }
  function down(event) {
    if (pointerId !== null || event.button !== 0) return;
    event.preventDefault();
    pointerId = event.pointerId;
    dragging = true;
    manualEdit.beginAdjustmentHistoryGesture('transform.rotation');
    beginDevelopDrag(pointerId, 'transform.rotation');
    last = { x: event.clientX, at: event.timeStamp };
    track.setPointerCapture?.(event.pointerId);
  }
  function move(event) {
    if (!dragging || !last || event.pointerId !== pointerId) return;
    const pixels = event.clientX - last.x;
    if (pixels === 0) return;
    const gain = gainFor(pixels, event.timeStamp - last.at);
    last = { x: event.clientX, at: event.timeStamp };
    emit(shown + (pixels / PX_PER_DEGREE) * gain);
  }
  function up(event) {
    if (!dragging || (event?.pointerId != null && event.pointerId !== pointerId)) return;
    const released = pointerId;
    pointerId = null;
    dragging = false;
    last = null;
    manualEdit.endAdjustmentHistoryGesture('transform.rotation');
    endDevelopDrag(released);
    if (track?.hasPointerCapture?.(released)) track.releasePointerCapture(released);
  }
  onDestroy(up);
  function keydown(event) {
    const step = event.shiftKey ? KEY_STEP_COARSE : KEY_STEP;
    if (event.key === 'ArrowLeft' || event.key === 'ArrowDown') emit(shown - step);
    else if (event.key === 'ArrowRight' || event.key === 'ArrowUp') emit(shown + step);
    else if (event.key === 'Home') emit(0);
    else return;
    event.preventDefault();
  }
</script>

<svelte:window onblur={up} />

<div class="straighten-dial">
  <span class="dial-heading">
    <span>{t('manualEdit.geometry.straightenAngle')}</span>
    <output>{shown.toFixed(1)}°</output>
  </span>
  <div class="dial-row">
  {#if onauto}
    <button type="button" class="dial-auto" title={autoTitle} disabled={autoBusy} onclick={onauto}>
      <svg class="dial-auto-icon" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M8 2.2 13.8 8 8 13.8 2.2 8Z" />
        <path d="M5.2 8h5.6" />
        <circle cx="8" cy="8" r="1.1" fill="currentColor" stroke="none" />
      </svg>
      {t('manualEdit.geometry.auto')}
    </button>
  {/if}
  <div
    bind:this={track}
    class="dial-track"
    class:is-dragging={dragging}
    role="slider"
    tabindex="0"
    aria-label={t('manualEdit.geometry.straightenAngle')}
    aria-valuemin={MIN}
    aria-valuemax={MAX}
    aria-valuenow={shown}
    style:--dial-step="{PX_PER_DEGREE}px"
    style:--dial-offset="{shown * PX_PER_DEGREE}px"
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    onlostpointercapture={up}
    ondblclick={() => emit(0)}
    onkeydown={keydown}
  >
    <span class="dial-ruler" aria-hidden="true"></span>
    <span class="dial-centre" aria-hidden="true"></span>
  </div>
  </div>
</div>

<style>
  .straighten-dial {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
  }
  .dial-heading {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }
  .dial-row {
    display: flex;
    align-items: stretch;
    gap: var(--space-2xs);
  }
  .dial-auto {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-3xs);
    padding: 0 var(--space-xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-input);
    color: var(--text);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
    cursor: pointer;
    transition: border-color var(--dur-fast) var(--ease-hover);
  }
  .dial-auto:not(:disabled):hover {
    border-color: var(--primary);
  }
  .dial-auto:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .dial-auto:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .dial-auto-icon {
    width: var(--space-sm);
    height: var(--space-sm);
    color: var(--primary);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linejoin: miter;
  }
  output {
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }
  .dial-track {
    position: relative;
    display: flex;
    flex: 1 1 auto;
    min-width: 0;
    align-items: center;
    min-height: var(--space-xl);
    overflow: hidden;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    cursor: ew-resize;
    touch-action: none;
  }
  .dial-track:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .dial-ruler {
    position: absolute;
    inset: 0;
    background-image:
      linear-gradient(to right, var(--text-muted) 0 1px, transparent 1px),
      linear-gradient(to right, var(--text-bright) 0 1px, transparent 1px);
    background-size:
      var(--dial-step) 35%,
      calc(var(--dial-step) * 5) 70%;
    background-position:
      calc(50% - var(--dial-offset)) 50%,
      calc(50% - var(--dial-offset)) 50%;
    background-repeat: repeat-x, repeat-x;
    opacity: 0.7;
  }
  .dial-track.is-dragging .dial-ruler {
    opacity: 1;
  }
  .dial-centre {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 50%;
    width: 1px;
    background: var(--primary);
    pointer-events: none;
  }
</style>
