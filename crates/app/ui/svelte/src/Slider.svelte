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
  import { clampNumber as clamp } from '../../shared/utils.js';
  import { onDestroy } from 'svelte';
  import { Tween } from 'svelte/motion';
  import { manualEdit, selectReadable } from './lib/store-bridge.js';
  import { applyAsShotSeed } from './lib/as-shot-seed.js';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';
  import { commitSpecValue } from './lib/spec-commit.js';
  import { LOG_STEPS, backendToLog, logToBackend, parseSliderNumber } from './lib/slider-mapping.js';
  import { GLIDE } from './lib/glide-meta.js';
  import { wantsGlide } from './lib/notify-intent.js';
  import { glideOptions } from './motion-preference.js';
  import Tooltip from './atoms/Tooltip.svelte';
  import ColorSwatch from './atoms/ColorSwatch.svelte';
  import { t } from './lib/i18n.js';

  // `scrub`: the label and the value both drag the value and a click alone
  // does nothing; a double click on the value types it, on the label resets.
  let { spec, variant = 'quiet', density = 'spacious', scrub = false } = $props();

  const DEFAULT_DRAG_RANGE = 200;
  const SHIFT_PRECISION = 5;
  const DRAG_SLOP = 3;

  const isLog = $derived(spec.mapping === 'log');
  const gradClass = $derived(spec.trackClass ?? '');
  const boldClass = $derived(spec.trackBold ? 'me-track-bold' : '');
  const chromaClass = $derived(
    spec.field === 'vibrance' || spec.path === 'vibrance'
      ? 'chroma-vibrance'
      : spec.field === 'saturation' || spec.path === 'saturation'
        ? 'chroma-saturation'
        : '',
  );
  const rangeMin = $derived(isLog ? 0 : spec.min);
  const rangeMax = $derived(isLog ? LOG_STEPS : spec.max);
  const rangeStep = $derived(isLog ? 1 : (spec.step ?? 1));
  const isBipolar = $derived(spec.min < 0 && spec.max > 0);
  const fmt = $derived(spec.format ?? defaultFormat(spec));
  const suffix = $derived(spec.suffix ? String(spec.suffix) : '');
  const originPct = $derived(
    clamp(
      rangeMax > rangeMin
        ? ((backendToRange(isBipolar ? 0 : spec.min) - rangeMin) / (rangeMax - rangeMin)) * 100
        : 0,
      0,
      100,
    ),
  );

  // Value plus the as-shot fields the display rule reads; the comparator
  // keeps a sibling's drag from re-evaluating this slider.
  const slice = selectReadable(
    (state) => ({
      value: readSpecValue(state, spec),
      photo: state?.photoPath ?? null,
      asShot: spec.asShotField ? state?.[spec.asShotField] : undefined,
      sentinel: spec.asShotSentinelField ? state?.adjustments?.[spec.asShotSentinelField] : undefined,
    }),
    (a, b) =>
      Object.is(a.value, b.value) &&
      a.photo === b.photo &&
      Object.is(a.asShot, b.asShot) &&
      Object.is(a.sentinel, b.sentinel),
  );
  const shown = $derived($slice);
  // Re-read through the current spec: a caller may swap it without a store
  // change (tonal-zones amount follows the selected zone).
  const rawValue = $derived.by(() => {
    shown.value;
    if (spec.value !== undefined) return spec.value;
    return readSpecValue(manualEdit.getState(), spec);
  });
  const photoPath = $derived(shown.photo);
  function shouldUseAsShotDisplay(value) {
    if (!spec.asShotField) return false;
    if (value === undefined || value === null) return true;

    const numeric = Number(value);
    if (!Number.isFinite(numeric)) return true;

    if (spec.asShotSentinelField) {
      const sentinel = Number(shown.sentinel);
      return numeric === 0 && Number.isFinite(sentinel) && sentinel <= 0;
    }

    return numeric <= 0;
  }

  function asShotDisplayValue(fallback) {
    const asShot = Number(shown.asShot);
    if (!Number.isFinite(asShot)) return spec.defaultValue ?? fallback;
    if (asShot > 0 || spec.asShotAllowZero) return asShot;
    return spec.defaultValue ?? fallback;
  }

  const backendValue = $derived.by(() => {
    let v = rawValue;
    if (shouldUseAsShotDisplay(v)) {
      v = asShotDisplayValue(v);
    }
    return v;
  });
  const targetPos = $derived(backendToRange(backendValue));

  let dragging = $state(false);
  const pos = new Tween(0);

  function applyExternalTarget(target, instant) {
    primed = true;
    if (pos.target === target) return;
    pos.set(target, glideOptions(instant));
  }

  let primed = false;
  let lastPhoto;
  $effect(() => {
    const tp = targetPos;
    const photo = photoPath;
    if (dragging || !Number.isFinite(tp)) return;
    const photoChanged = photo !== lastPhoto;
    lastPhoto = photo;
    applyExternalTarget(tp, photoChanged || !primed || !wantsGlide());
  });

  const shownBackend = $derived(rangeToBackend(pos.current));
  const badgeText = $derived(fmt(shownBackend) + suffix);
  const isModified = $derived(
    spec.defaultValue === undefined
      ? Number(shownBackend) !== 0
      : Math.abs(Number(shownBackend) - Number(spec.defaultValue)) > 1e-4,
  );
  const progressPct = $derived(
    clamp(rangeMax > rangeMin ? ((pos.current - rangeMin) / (rangeMax - rangeMin)) * 100 : 0, 0, 100),
  );
  const rangeReverse = $derived(progressPct < originPct);
  const colorIntensityPct = $derived.by(() => {
    const neutral = Number(spec.defaultValue ?? 0);
    const span = Math.max(Math.abs(spec.min - neutral), Math.abs(spec.max - neutral));
    const intensity = span > 0 ? (Math.abs(Number(shownBackend) - neutral) / span) * 100 : 0;
    return clamp(Math.round(intensity * 10000) / 10000, 0, 100);
  });

  function commitBackend(backend) {
    applyAsShotSeed(spec);
    if (spec.commit) spec.commit(backend, manualEdit);
    else commitSpecValue(spec, backend);
  }
  function commitRange(raw) {
    pos.set(raw, { duration: 0 });
    commitBackend(rangeToBackend(raw));
  }
  function onInput(e) {
    commitRange(Number(e.currentTarget.value));
  }
  // A click on the track followed at once by a grab and drag is a double click
  // for the browser: the press that travelled is a drag and resets nothing.
  let pressX = 0;
  let grab = null;
  function onRangeDown(e) {
    pressX = e.clientX;
    startDrag();
    if (e.button !== 0 || e.pointerType === 'touch') return;
    // A press on or near the thumb drags it from where it is; the native
    // control would first jump it under the pointer.
    const input = e.currentTarget;
    const rect = input.getBoundingClientRect();
    const style = getComputedStyle(input);
    const thumb = parseFloat(style.getPropertyValue('--slider-thumb-width'));
    const reach = parseFloat(style.getPropertyValue('--slider-thumb-void-inline'));
    const travel = rect.width - thumb;
    const span = rangeMax - rangeMin;
    if (!(travel > 0) || !(span > 0) || !Number.isFinite(reach)) return;
    const centre = rect.left + thumb / 2 + ((pos.current - rangeMin) / span) * travel;
    if (Math.abs(e.clientX - centre) > reach) return;
    e.preventDefault();
    input.focus();
    try {
      input.setPointerCapture(e.pointerId);
    } catch {}
    grab = { pointerId: e.pointerId, x: e.clientX, start: pos.current, perPx: span / travel };
  }
  function onRangeMove(e) {
    if (e.pointerId !== grab?.pointerId) return;
    const next = snapRange(grab.start + (e.clientX - grab.x) * grab.perPx);
    if (next !== pos.target) commitRange(next);
  }
  function onRangeDblClick(e) {
    if (Math.abs(e.clientX - pressX) < DRAG_SLOP) onReset();
  }
  function onReset() {
    applyAsShotSeed(spec);
    const def = spec.defaultValue ?? (isLog ? spec.min : 0);
    if (spec.commit) spec.commit(def, manualEdit, GLIDE);
    else commitSpecValue(spec, def, GLIDE);
  }

  let editing = $state(false);
  let editText = $state('');
  let scrubFrom = null;

  function snapRange(raw) {
    const step = rangeStep || 1;
    return clamp(Math.round((raw - rangeMin) / step) * step + rangeMin, rangeMin, rangeMax);
  }
  function valDown(e) {
    if (scrubFrom || e.button !== 0) return;
    scrubFrom = { x: e.clientX, start: pos.current, moved: false, pointerId: e.pointerId };
    startDrag();
    beginDevelopDrag(e.pointerId, spec.field ?? spec.path ?? '');
    try {
      e.currentTarget.setPointerCapture?.(e.pointerId);
    } catch {}
  }
  function valMove(e) {
    if (!scrubFrom || e.pointerId !== scrubFrom.pointerId) return;
    const dx = e.clientX - scrubFrom.x;
    if (!scrubFrom.moved && Math.abs(dx) < DRAG_SLOP) return;
    scrubFrom.moved = true;
    const dragRange = (spec.dragRange ?? DEFAULT_DRAG_RANGE) * (e.shiftKey ? SHIFT_PRECISION : 1);
    commitRange(snapRange(scrubFrom.start + (dx / dragRange) * (rangeMax - rangeMin)));
  }
  function endScrub() {
    if (!scrubFrom) return;
    endDevelopDrag(scrubFrom?.pointerId);
    scrubFrom = null;
    endDrag();
  }
  function valUp() {
    if (!scrubFrom) return;
    const wasScrub = scrubFrom?.moved;
    endScrub();
    if (!wasScrub && !scrub) startEdit();
  }
  function startEdit() {
    editText = fmt(shownBackend).replace('−', '-').replace(/^\+/, '');
    editing = true;
  }
  function commitEdit() {
    const v = parseSliderNumber(editText);
    editing = false;
    if (v === null) return;
    commitRange(snapRange(backendToRange(clamp(v, spec.min, spec.max))));
  }
  function onEditKey(e) {
    if (e.key === 'Enter') commitEdit();
    else if (e.key === 'Escape') editing = false;
  }
  function focusSelect(node) {
    node.focus();
    node.select();
  }
  function labelReset(node) {
    const handler = () => onReset();
    node.addEventListener('dblclick', handler);
    return {
      destroy() {
        node.removeEventListener('dblclick', handler);
      },
    };
  }
  /// With `scrub`, the label drags the value as its number does.
  function labelScrub(node, enabled) {
    const handlers = [['pointerdown', valDown], ['pointermove', valMove], ['pointerup', valUp],
      ['pointercancel', endScrub], ['lostpointercapture', endScrub]];
    const bind = (on) => handlers.forEach(([type, handler]) =>
      (on ? node.addEventListener(type, handler) : node.removeEventListener(type, handler)));
    if (enabled) bind(true);
    return {
      update(next) {
        if (next === enabled) return;
        bind(next);
        enabled = next;
      },
      destroy() {
        if (enabled) bind(false);
      },
    };
  }
  function startDrag() {
    if (dragging) return;
    dragging = true;
    window.addEventListener('pointerup', endDrag, true);
    window.addEventListener('pointercancel', endDrag, true);
  }
  function endDrag() {
    if (!dragging) return;
    dragging = false;
    grab = null;
    window.removeEventListener('pointerup', endDrag, true);
    window.removeEventListener('pointercancel', endDrag, true);
    spec.onEnd?.();
  }
  function cancelDrag() {
    endScrub();
    endDrag();
  }
  onDestroy(cancelDrag);

  function backendToRange(value) {
    const n = Number(value);
    if (value === undefined || value === null || Number.isNaN(n)) return NaN;
    return isLog ? backendToLog(n, spec.min, spec.max) : n;
  }
  function rangeToBackend(rangePos) {
    if (isLog) return logToBackend(Number(rangePos), spec.min, spec.max);
    return (spec.step ?? 1) < 1 || spec.float ? parseFloat(rangePos) : parseInt(rangePos, 10);
  }
  function defaultFormat(s) {
    const step = s.step ?? 1;
    const showNeg = (n) => '−' + Math.abs(n);
    const showNegFloat = (n, d) => '−' + Math.abs(n).toFixed(d);
    // Decimals follow the step: a float field moved in whole steps reads as an
    // integer ("50", not "50.00"); only a fractional step shows its digits.
    if (step < 1 || s.float) {
      const decimals = String(step).includes('.') ? String(step).split('.')[1].length : 0;
      return (v) => {
        const n = Number(v);
        if (Number.isNaN(n)) return '';
        const shown = Number(n.toFixed(decimals));
        if (shown < 0) return showNegFloat(shown, decimals);
        return (s.min < 0 && shown > 0 ? '+' : '') + Math.abs(shown).toFixed(decimals);
      };
    }
    return (v) => {
      const n = Number(v);
      if (Number.isNaN(n)) return '';
      if (n < 0) return showNeg(n);
      if (s.min < 0 && n > 0) return `+${n}`;
      return `${n}`;
    };
  }
  function readSpecValue(state, s) {
    if (s.value !== undefined) return s.value;
    if (s.read) return s.read(state);
    const adj = state?.adjustments;
    if (!adj) return undefined;
    return s.field ? adj[s.field] : readPath(adj, s.path);
  }
  function readPath(obj, path) {
    return path.split('.').reduce((acc, k) => (acc == null ? acc : acc[k]), obj);
  }
</script>

<svelte:window onblur={cancelDrag} />

<div
  class="me-slider variant-{variant} density-{density}"
  class:scrub
  class:no-label={spec.hideLabel}
  class:is-dragging={dragging}
  style:--range-progress={`${progressPct}%`}
  style:--range-origin={`${originPct}%`}
  style:--range-intensity={`${colorIntensityPct}%`}
  style:--range-ramp={spec.rangeRamp}
>
  {#if !spec.hideLabel}
    <span class="me-slider-label" use:labelReset use:labelScrub={scrub}>
      {#if spec.swatchColor}
        <ColorSwatch color={spec.swatchColor} />
      {/if}
      {#if spec.tooltipKey}
        <Tooltip text={t(spec.tooltipKey, spec.tooltipParams)} placement="right">
          <span class="me-slider-label-text has-tip">{t(spec.labelKey)}</span>
        </Tooltip>
      {:else}
        <span class="me-slider-label-text" title={t(spec.labelKey)}>{t(spec.labelKey)}</span>
      {/if}
    </span>
  {/if}
  <span
    class="me-slider-track {gradClass} {chromaClass} {boldClass}"
    class:range-bipolar={isBipolar}
    class:range-reverse={rangeReverse}
    class:me-ramp={Boolean(spec.rangeRamp)}
    aria-hidden="true"
  ></span>
  <input
    class="me-slider-range"
    type="range"
    data-field={spec.field ?? spec.path}
    min={rangeMin}
    max={rangeMax}
    step={rangeStep}
    value={pos.current}
    oninput={onInput}
    ondblclick={onRangeDblClick}
    onpointerdown={onRangeDown}
    onpointermove={onRangeMove}
    onpointerup={endDrag}
    onpointercancel={endDrag}
    aria-label={t(spec.labelKey)}
  />
  {#if editing}
    <input
      class="me-slider-value-input"
      type="text"
      inputmode="decimal"
      bind:value={editText}
      onblur={commitEdit}
      onkeydown={onEditKey}
      use:focusSelect
      aria-label={t(spec.labelKey)}
    />
  {:else}
    <button
      type="button"
      class="me-slider-value"
      class:is-modified={isModified}
      onpointerdown={valDown}
      onpointermove={valMove}
      onpointerup={valUp}
      onpointercancel={endScrub}
      onlostpointercapture={endScrub}
      onclick={() => !editing && !scrub && startEdit()}
      ondblclick={() => scrub && startEdit()}
    >{badgeText}</button>
  {/if}
</div>

<style>
  .me-slider {
    /* 11ch fits the longest labels whole; the group indent is subtracted so
       every track starts on the same line. */
    --me-label-w: calc(11ch - var(--me-label-indent, 0px));
    --me-value-w: 42px;
    --me-track-column: 2;
    --me-thumb-offset: calc((var(--slider-track-size) - var(--slider-thumb-height)) / 2);
    --me-track-neutral: color-mix(in srgb, var(--text-muted) 28%, transparent);
    --me-fill-neutral: color-mix(in srgb, var(--text-muted) 67%, transparent);
    --me-track-color: var(--me-track-neutral);
    --me-fill-color: var(--me-fill-neutral);
    --me-thumb-stroke: color-mix(in srgb, var(--text-muted) 72%, transparent);
    display: grid;
    grid-template-columns: var(--me-label-w) 1fr var(--me-value-w);
    align-items: center;
    column-gap: var(--space-2xs);
    padding: 0;
  }
  .me-slider.density-spacious {
    padding-block: var(--space-3xs);
  }
  .me-slider.no-label {
    --me-track-column: 1;
    grid-template-columns: 1fr var(--me-value-w);
  }
  .scrub .me-slider-label { cursor: ew-resize; touch-action: none; }
  .me-slider-label {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
    color: var(--text);
    font-size: var(--fs-2xs);
    user-select: none;
  }
  .me-slider-label-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .me-slider-label :global(.kit-tooltip) {
    min-width: 0;
  }
  .me-slider-label-text.has-tip {
    text-decoration: underline dotted var(--muted-border);
    text-underline-offset: var(--space-3xs);
    cursor: help;
  }
  /* The value and the track take a 24 px tall hit area (WCAG 2.5.8) from
     padding the row does not see: the negative margin gives it back, so rows
     keep their pitch and stay clear of each other's areas. */
  .me-slider-value {
    --me-value-hit: calc((24px - 1em) / 2);
    margin-block: calc(var(--me-value-hit) * -1);
    padding: var(--me-value-hit) 0;
    color: var(--text-muted);
    background: transparent;
    border: 0;
    font-family: inherit;
    font-size: var(--fs-2xs);
    line-height: 1;
    font-variant-numeric: tabular-nums;
    text-align: right;
    text-transform: none;
    white-space: nowrap;
    cursor: ew-resize;
    touch-action: none;
    user-select: none;
    transition: color var(--dur-fast) var(--ease-hover);
  }
  .me-slider-value.is-modified {
    font-weight: 600;
  }
  .variant-develop:hover,
  .variant-develop:focus-within,
  .variant-develop.is-dragging {
    --me-fill-color: var(--primary);
    --me-thumb-stroke: var(--primary);
  }
  .variant-develop:hover .me-slider-value,
  .variant-develop:focus-within .me-slider-value,
  .variant-develop.is-dragging .me-slider-value {
    color: var(--primary);
  }
  .me-slider-value-input {
    width: 100%;
    min-width: 0;
    padding: 0;
    color: var(--text);
    background: var(--bg-input);
    border: 1px solid var(--primary);
    border-radius: var(--radius-sm);
    font-family: inherit;
    font-size: var(--fs-2xs);
    font-variant-numeric: tabular-nums;
    text-align: right;
  }
  /* The fill and the thumb's gap measure from the left in every language. */
  .me-slider-track {
    direction: ltr;
    --range-start: min(var(--range-progress), var(--range-origin));
    --range-end: max(var(--range-progress), var(--range-origin));
    --me-thumb-void: var(--slider-thumb-void-inline);
    --range-void-start: max(0%, calc(var(--range-progress) - var(--me-thumb-void)));
    --range-void-end: min(100%, calc(var(--range-progress) + var(--me-thumb-void)));
    transition: --me-thumb-void var(--dur-spring) var(--ease-spring);
    --me-track-background: linear-gradient(
      90deg,
      transparent 0,
      var(--me-track-color) min(var(--slider-edge-fade), var(--range-void-start)),
      var(--me-track-color) var(--range-void-start),
      transparent var(--range-void-start),
      transparent var(--range-void-end),
      var(--me-track-color) var(--range-void-end),
      var(--me-track-color) max(calc(100% - var(--slider-edge-fade)), var(--range-void-end)),
      transparent 100%
    );
    --me-track-mask: linear-gradient(
      90deg,
      transparent 0,
      var(--text) min(var(--slider-edge-fade), var(--range-void-start)),
      var(--text) var(--range-void-start),
      transparent var(--range-void-start),
      transparent var(--range-void-end),
      var(--text) var(--range-void-end),
      var(--text) max(calc(100% - var(--slider-edge-fade)), var(--range-void-end)),
      transparent 100%
    );
    grid-column: var(--me-track-column);
    grid-row: 1;
    align-self: center;
    width: 100%;
    height: var(--slider-track-size);
    background-color: transparent;
    background-image: var(--me-track-background);
    background-position: center;
    background-repeat: no-repeat;
    background-size: calc(100% - var(--slider-thumb-width)) 100%;
    pointer-events: none;
  }
  /* Left to right in every language, like the track: the drag maths and the
     thumb's hit test measure from the left edge. */
  .me-slider input.me-slider-range {
    direction: ltr;
    -webkit-appearance: none;
    appearance: none;
    grid-column: var(--me-track-column);
    grid-row: 1;
    --me-range-hit: max(0px, calc((24px - var(--slider-hit-size)) / 2));
    width: 100%;
    height: calc(var(--slider-hit-size) + 2 * var(--me-range-hit));
    margin: calc(var(--me-range-hit) * -1) 0;
    background: transparent;
    border: 0;
    border-radius: 0;
    box-shadow: none;
    cursor: pointer;
    --me-thumb-move: var(--dur-spring) var(--ease-spring);
    --me-thumb-transition:
      border-color var(--dur-fast) var(--ease-hover),
      box-shadow var(--dur-fast) var(--ease-hover),
      transform var(--me-thumb-move),
      border-radius var(--me-thumb-move);
  }
  .me-slider.is-dragging input.me-slider-range {
    --me-thumb-move: var(--dur-press) var(--ease-out);
  }
  /* The gap keeps its width around the wider thumb. */
  .me-slider.is-dragging .me-slider-track {
    --me-thumb-void: calc(var(--slider-thumb-void-inline) + var(--slider-thumb-width) * (var(--slider-thumb-grip) - 1) / 2);
    transition-duration: var(--dur-press);
    transition-timing-function: var(--ease-out);
  }
  .variant-develop .me-slider-track:not(.me-temperature-gradient, .me-tint-gradient, .me-saturation-gradient, .me-chroma-contrast-gradient, .me-defringe-purple-gradient, .me-defringe-green-gradient, .me-ramp, .range-bipolar) {
    --me-track-background: linear-gradient(
      90deg,
      transparent 0,
      var(--me-fill-color) min(var(--slider-trail-fade), var(--range-void-start)),
      var(--me-fill-color) var(--range-void-start),
      transparent var(--range-void-start),
      transparent var(--range-void-end),
      var(--me-track-color) var(--range-void-end),
      var(--me-track-color) max(calc(100% - var(--slider-edge-fade)), var(--range-void-end)),
      transparent 100%
    );
  }
  .variant-develop .me-slider-track.range-bipolar:not(.me-temperature-gradient, .me-tint-gradient, .me-saturation-gradient, .me-chroma-contrast-gradient, .me-defringe-purple-gradient, .me-defringe-green-gradient, .me-ramp, .range-reverse) {
    --me-track-background: linear-gradient(
      90deg,
      transparent 0,
      var(--me-track-color) min(var(--slider-edge-fade), var(--range-start)),
      var(--me-track-color) var(--range-start),
      var(--me-fill-color) min(calc(var(--range-start) + var(--slider-trail-fade)), var(--range-void-start)),
      var(--me-fill-color) var(--range-void-start),
      transparent var(--range-void-start),
      transparent var(--range-void-end),
      var(--me-track-color) var(--range-void-end),
      var(--me-track-color) max(calc(100% - var(--slider-edge-fade)), var(--range-void-end)),
      transparent 100%
    );
  }
  .variant-develop .me-slider-track.range-bipolar.range-reverse:not(.me-temperature-gradient, .me-tint-gradient, .me-saturation-gradient, .me-chroma-contrast-gradient, .me-defringe-purple-gradient, .me-defringe-green-gradient, .me-ramp) {
    --me-track-background: linear-gradient(
      90deg,
      transparent 0,
      var(--me-track-color) min(var(--slider-edge-fade), var(--range-void-start)),
      var(--me-track-color) var(--range-void-start),
      transparent var(--range-void-start),
      transparent var(--range-void-end),
      var(--me-fill-color) var(--range-void-end),
      var(--me-fill-color) max(calc(var(--range-end) - var(--slider-trail-fade)), var(--range-void-end)),
      var(--me-track-color) max(var(--range-end), var(--range-void-end)),
      var(--me-track-color) max(calc(100% - var(--slider-edge-fade)), var(--range-end), var(--range-void-end)),
      transparent 100%
    );
  }
  .chroma-vibrance {
    --me-chroma-color: var(--slider-chroma-vibrance);
  }
  .chroma-saturation {
    --me-chroma-color: var(--slider-chroma-saturation);
  }
  .variant-develop :is(.chroma-vibrance, .chroma-saturation) {
    --me-fill-color: color-mix(
      in srgb,
      var(--me-fill-neutral) calc(100% - var(--range-intensity)),
      var(--me-chroma-color) var(--range-intensity)
    );
    --me-track-color: color-mix(
      in srgb,
      var(--me-track-neutral) calc(100% - var(--range-intensity)),
      var(--me-chroma-color) var(--range-intensity)
    );
  }
  .me-slider input.me-slider-range:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .me-slider input.me-slider-range::-webkit-slider-runnable-track {
    height: var(--slider-track-size);
    background: transparent;
    border: 0;
    border-radius: var(--radius-pill);
    box-shadow: none;
  }
  .me-slider input.me-slider-range::-moz-range-track {
    height: var(--slider-track-size);
    background: transparent;
    border: 0;
    border-radius: var(--radius-pill);
    box-shadow: none;
  }
  .me-slider input.me-slider-range::-webkit-slider-thumb {
    -webkit-appearance: none;
    appearance: none;
    width: var(--slider-thumb-width);
    height: var(--slider-thumb-height);
    margin-top: var(--me-thumb-offset);
    background: var(--bg-elevated);
    border: 1px solid var(--me-thumb-stroke);
    border-radius: var(--radius-sm);
    box-shadow:
      inset 0 0 0 1px var(--surface-glint);
    cursor: pointer;
    transition: var(--me-thumb-transition);
  }
  .me-slider.is-dragging input.me-slider-range::-webkit-slider-thumb {
    transform: scaleX(var(--slider-thumb-grip));
    border-radius: calc(var(--radius-sm) / var(--slider-thumb-grip)) / var(--radius-sm);
  }
  .me-slider.is-dragging input.me-slider-range::-moz-range-thumb {
    transform: scaleX(var(--slider-thumb-grip));
    border-radius: calc(var(--radius-sm) / var(--slider-thumb-grip)) / var(--radius-sm);
  }
  .me-slider input.me-slider-range::-moz-range-thumb {
    width: var(--slider-thumb-width);
    height: var(--slider-thumb-height);
    background: var(--bg-elevated);
    border: 1px solid var(--me-thumb-stroke);
    border-radius: var(--radius-sm);
    box-shadow:
      inset 0 0 0 1px var(--surface-glint);
    cursor: pointer;
    transition: var(--me-thumb-transition);
  }
  .me-slider-track.me-temperature-gradient {
    --me-track-background: var(--wb-temp-track);
  }
  .me-slider-track.me-tint-gradient {
    --me-track-background: var(--wb-tint-track);
  }
  .me-slider-track.me-saturation-gradient {
    --me-track-background: var(--saturation-track);
  }
  .me-slider-track.me-chroma-contrast-gradient {
    --me-track-background: var(--chroma-contrast-track);
  }
  .me-slider-track.me-defringe-purple-gradient {
    --me-track-background: var(--defringe-purple-track);
  }
  .me-slider-track.me-defringe-green-gradient {
    --me-track-background: var(--defringe-green-track);
  }
  .me-slider-track.me-ramp {
    --me-track-background: var(--range-ramp);
  }
  .me-slider-track:is(
      .me-temperature-gradient,
      .me-tint-gradient,
      .me-saturation-gradient,
      .me-chroma-contrast-gradient,
      .me-defringe-purple-gradient,
      .me-defringe-green-gradient,
      .me-ramp
    ) {
    -webkit-mask-image: var(--me-track-mask);
    mask-image: var(--me-track-mask);
    -webkit-mask-position: center;
    mask-position: center;
    -webkit-mask-repeat: no-repeat;
    mask-repeat: no-repeat;
    -webkit-mask-size: calc(100% - var(--slider-thumb-width)) 100%;
    mask-size: calc(100% - var(--slider-thumb-width)) 100%;
  }
  .me-slider-track.me-track-bold {
    height: var(--radius);
  }
</style>
