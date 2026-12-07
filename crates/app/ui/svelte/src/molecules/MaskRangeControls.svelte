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
  // A Range mask on the Point Color controls: the eyedropper picks the colour
  // (or the luminance) under the pointer, the field and the bars shape the
  // bands, and Show paints what the mask takes on the photo.
  import { onDestroy, untrack } from 'svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import PointColorField from './PointColorField.svelte';
  import PointColorBars from './PointColorBars.svelte';
  import { manualEdit, selectReadable } from '../lib/store-bridge.js';
  import { maskData, maskId, maskKind } from '../lib/masks.js';
  import { findMask, updateMaskList } from '../lib/mask-tree.js';
  import { setPointColorRange } from '../lib/mask-ui-state.svelte.js';
  import { beginViewerPick } from '../lib/viewer-pick-session.js';
  import { cancelPointColorRequest } from '../lib/point-color-request.js';
  import { pickRangeAt } from '../lib/mask-at-point.js';
  import { beginDevelopDrag, endDevelopDrag } from '../lib/develop-drag.js';
  import { follower } from '../lib/follower.js';
  import {
    barsToBand, markerToBand, rangeBars, rangeChart, rangeMarker, rangeOrigin, rangePlanes,
  } from '../lib/range-band.js';
  import { maskSelectionMap } from '../../features/manual-edit/api.js';
  import { showToast } from '../../shared/toast.js';
  import { t } from '../lib/i18n.js';

  // `compact`: the mask bar's form, the eyedropper and the bars only.
  // `view`: the map view follows it (the mask bar's eye) instead of a Show of
  // its own.
  let { mask, compact = false, view = null } = $props();
  const followsEye = $derived(view !== null);

  const id = $derived(maskId(mask));
  const kind = $derived(maskKind(mask));
  const data = $derived(maskData(mask));
  const color = $derived(data.color_range ?? {});
  const luminance = $derived(data.luminance_range ?? {});
  const showColor = $derived(kind !== 'LuminanceRange');
  const showLuminance = $derived(kind !== 'ColorRange');
  // The bands are drawn around the picked colour; without one, around where
  // they stood when the mask was opened, so a drag does not move its own axis.
  const pickKey = $derived(JSON.stringify(color.sampled_color ?? null));
  let anchor = $state(null);
  $effect(() => {
    pickKey;
    anchor = untrack(() => rangeOrigin(color, luminance));
  });
  const origin = $derived(anchor ?? rangeOrigin(color, luminance));
  const chart = $derived(rangeChart(color, luminance, origin));
  const bars = $derived(rangeBars(color, luminance, origin));
  const planes = $derived(showColor ? rangePlanes(color, luminance, origin) : null);
  const marker = $derived(rangeMarker(color, luminance, origin));
  const axes = $derived(showColor ? null : ['lightness']);

  const photoPath = selectReadable((state) => state?.photoPath ?? '');
  const ready = selectReadable((state) => !!state?.photoPath && !!state?.adjustments && !state?.loading);
  let picking = $state(false);
  let stopPick = null;
  let shown = $state(false);
  let requestSerial = 0;
  let gesture = null;

  function patch(fields) {
    const masks = manualEdit.getState()?.adjustments?.masks ?? [];
    if (findMask(masks, id)) manualEdit.setAdjustmentField('masks', updateMaskList(masks, id, (current) => ({ ...current, ...fields })));
  }

  function commitBars(next) {
    const axis = ['hue', 'chroma', 'lightness'].find((key) => JSON.stringify(next[key]) !== JSON.stringify(bars[key]));
    if (axis) patch(barsToBand(axis, next[axis], color, luminance, origin));
  }

  function beginGesture(pointerId) {
    endGesture();
    gesture = { pointerId };
    manualEdit.beginAdjustmentHistoryGesture('masks');
    beginDevelopDrag(pointerId, 'masks');
  }

  function endGesture() {
    if (gesture === null) return;
    const { pointerId } = gesture;
    gesture = null;
    manualEdit.endAdjustmentHistoryGesture('masks');
    endDevelopDrag(pointerId);
  }

  async function pickAt(point) {
    const request = ++requestSerial;
    const requestMask = id;
    try {
      await pickRangeAt(point, requestMask, () => request === requestSerial && requestMask === id);
    } catch (error) {
      if (request === requestSerial) showToast(String(error), 'error');
    }
  }

  function togglePick() {
    if (picking) {
      stopPick?.();
      return;
    }
    picking = true;
    stopPick = beginViewerPick({
      mode: 'point-color',
      onCommit: (point) => {
        picking = false;
        void pickAt(point);
      },
      onCancel: () => {
        picking = false;
      },
    });
  }

  // What the mask takes keeps the photo, the rest turns grey; it follows
  // the bands and the source the selection reads.
  const wantView = follower(
    ({ maskId: requestMask, state }) => maskSelectionMap(requestMask, state),
    (value, job, latest, error) => {
      if (!wantView.current()) return;
      if (error) {
        setPointColorRange(null);
        return;
      }
      if (value && latest) setPointColorRange({ maskId: job.input.maskId, global: false, ...value });
    },
  );
  const source = selectReadable((state) => state);
  const viewKey = $derived((followsEye ? view : shown) ? JSON.stringify([
    $source?.photoPath, { ...($source?.adjustments ?? {}), masks: null }, $source?.lrSeamV1, $source?.mood,
    $source?.cropTool, id, color, luminance, data.adjustments?.selection_refinement,
  ]) : '');
  $effect(() => {
    const key = viewKey;
    if (!key) {
      wantView('');
      setPointColorRange(null);
      return;
    }
    wantView(key, { maskId: id, state: manualEdit.getState() });
  });

  onDestroy(() => {
    requestSerial += 1;
    stopPick?.();
    cancelPointColorRequest(manualEdit);
    wantView('');
    setPointColorRange(null);
    endGesture();
  });
</script>

<div class="range" class:compact>
  <div class="range-toolbar">
    <button
      type="button"
      class="range-pick"
      class:active={picking}
      disabled={!$ready}
      aria-pressed={picking}
      aria-label={t(showColor ? 'manualEdit.masks.pickColor' : 'manualEdit.masks.pickLuminance')}
      title={t(showColor ? 'manualEdit.masks.pickColor' : 'manualEdit.masks.pickLuminance')}
      onclick={togglePick}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <circle cx="8" cy="8" r="4.6" />
        <path d="M8 1.5v2.2M8 12.3v2.2M1.5 8h2.2M12.3 8h2.2" />
        <circle cx="8" cy="8" r="1" fill="currentColor" stroke="none" />
      </svg>
    </button>
    {#if !compact}
    <span class="range-hint">{picking ? t('manualEdit.masks.pointColor.picking') : ''}</span>
    {/if}
    {#if !followsEye}
    <button
      type="button"
      class="range-show"
      class:active={shown}
      aria-pressed={shown}
      disabled={!$photoPath}
      onclick={() => (shown = !shown)}
    >
      <MenuIcon name="view" size={14} />
      {t('manualEdit.masks.pointColor.showRange')}
    </button>
    {/if}
  </div>
  {#if showColor && !compact}
    <PointColorField
      {chart}
      {planes}
      hue={marker.hue}
      saturation={marker.saturation}
      brightness={marker.brightness}
      oncommit={(change) => patch(markerToBand(change, color, luminance, origin))}
      ongesture={(active, pointerId) => (active ? beginGesture(pointerId) : endGesture())}
    />
  {/if}
  <PointColorBars
    {chart}
    {bars}
    {axes}
    bare={compact && !showColor}
    oncommit={commitBars}
    ongesture={(active, pointerId) => (active ? beginGesture(pointerId) : endGesture())}
  />
  {#if showLuminance && !showColor && !compact}
    <div class="range-values">
      <span>{t('manualEdit.masks.minimum')} {Math.round(luminance.min ?? 0)}</span>
      <span>{t('manualEdit.masks.maximum')} {Math.round(luminance.max ?? 100)}</span>
    </div>
  {/if}
</div>

<style>
  .range { display: grid; gap: var(--space-xs); }
  .range.compact { display: flex; align-items: center; }
  .range.compact .range-toolbar { min-height: 0; }
  .range.compact :global(.pcb) { width: calc(var(--space-xl) * 7.5); }
  .range.compact .range-pick { border: 0; }
  .range-toolbar { display: flex; align-items: center; gap: var(--space-xs); min-height: var(--space-xl); }
  .range-hint { flex: 1; color: var(--text-muted); font: 600 var(--fs-2xs) / 1 var(--mono); text-transform: uppercase; letter-spacing: var(--track-snug); }
  .range-pick {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-xl);
    height: var(--space-xl);
    padding: 0;
    color: var(--text-bright);
    background: transparent;
    border: 1px solid var(--border-light);
    border-radius: 50%;
    cursor: pointer;
  }
  .range-pick:hover:not(:disabled), .range-pick:focus-visible, .range-pick.active { color: var(--primary); border-color: var(--primary); outline: none; }
  .range-pick:disabled { opacity: 0.35; cursor: default; }
  .range-pick svg { width: var(--space-md); height: var(--space-md); fill: none; stroke: currentColor; stroke-width: 1.4; stroke-linecap: round; stroke-linejoin: round; }
  .range-show {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--text-muted);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
    cursor: pointer;
  }
  .range-show:hover, .range-show:focus-visible { color: var(--text-bright); border-color: var(--border-light); outline: none; }
  .range-show.active { color: var(--text-bright); border-color: var(--text-muted); }
  .range-values { display: flex; justify-content: space-between; color: var(--text-muted); font: var(--fs-2xs) / 1.4 var(--mono); }
</style>
