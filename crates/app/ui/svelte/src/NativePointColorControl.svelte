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
  import MenuIcon from './atoms/MenuIcon.svelte';
  import Slider from './Slider.svelte';
  import Subsection from './Subsection.svelte';
  import PointColorField from './molecules/PointColorField.svelte';
  import PointColorBars from './molecules/PointColorBars.svelte';
  import SkinToneStatus from './molecules/SkinToneStatus.svelte';
  import { beginViewerPick } from './lib/viewer-pick-session.js';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { cancelPointColorRequest, requestPointColor } from './lib/point-color-request.js';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';
  import { follower } from './lib/follower.js';
  import { displayedColor } from './lib/displayed-color.js';
  import { findMask } from './lib/mask-tree.js';
  import { maskData, maskId } from './lib/masks.js';
  import { setPointColorRange } from './lib/mask-ui-state.svelte.js';
  import {
    pickNativePointColor,
    pointColorChart,
    pointColorField,
    pointColorRangeMap,
  } from '../../features/manual-edit/api.js';
  import { showToast } from '../../shared/toast.js';
  import { t } from './lib/i18n.js';

  // With a mask the samples are that mask's; without, the frame-wide row's.
  let { mask = null, onupdate } = $props();

  const NEUTRAL = {
    hue: 0, saturation: 1, brightness: 1, variance: 0, hue_variance: 0, chroma_variance: 0, lightness_variance: 0, skin_tone: 0,
  };
  const CONTROLS = [
    { field: 'hue', min: -180, max: 180, suffix: '°', ramp: 'hueRamp' },
    {
      field: 'saturation',
      min: -100,
      max: 100,
      ramp: 'saturationRamp',
      toUi: (value) => (value - 1) * 100,
      fromUi: (value) => 1 + value / 100,
    },
    {
      field: 'brightness',
      min: -100,
      max: 100,
      ramp: 'brightnessRamp',
      toUi: (value) => (value - 1) * 100,
      fromUi: (value) => 1 + value / 100,
    },
    // The joint variance is a legacy XMP field; shown only where a sample carries it.
    { field: 'variance', min: -100, max: 100, legacy: true },
    { field: 'hue_variance', min: -100, max: 100 },
    { field: 'chroma_variance', min: -100, max: 100 },
    { field: 'lightness_variance', min: -100, max: 100 },
  ];

  const id = $derived(mask ? maskId(mask) : null);
  const photoPath = $derived($manualEditStore?.photoPath ?? '');
  const adjustments = $derived($manualEditStore?.adjustments);
  const local = $derived(owner(adjustments));
  const samples = $derived(local?.native_point_colors ?? []);
  // The XMP Point Color fields ride along untouched for the round trip.
  let selectedId = $state('');
  const selected = $derived(samples.find((sample) => sample.id === selectedId) ?? samples.at(-1));
  const loading = $derived(!!$manualEditStore?.loading);
  const canPick = $derived(!!photoPath && !!adjustments && !loading);

  let picking = $state(null);
  let requestSerial = 0;
  let chart = $state(null);
  let planes = $state(null);
  let rangeShown = $state(false);
  let rangeHold = $state(false);
  let gesture = null;

  // The adjustments that own the samples: the mask's, or the photo's.
  function owner(state) {
    return mask ? maskData(findMask(state?.masks ?? [], id))?.adjustments : state;
  }

  function findSample(state, sampleId) {
    return owner(state?.adjustments)?.native_point_colors?.find((sample) => sample.id === sampleId);
  }

  function replace(next) {
    if (mask) onupdate?.('adjustments.native_point_colors', next);
    else manualEdit.setAdjustmentField('native_point_colors', next);
  }

  function patchSample(sampleId, patch) {
    const current = owner(manualEdit.getState()?.adjustments)?.native_point_colors ?? [];
    replace(current.map((sample) => (sample.id === sampleId ? { ...sample, ...patch } : sample)));
  }

  function removeSample(sampleId) {
    const index = samples.findIndex((sample) => sample.id === sampleId);
    const next = samples.filter((sample) => sample.id !== sampleId);
    selectedId = next[Math.min(index, next.length - 1)]?.id ?? '';
    replace(next);
  }

  function swatch(sample) {
    const [r, g, b] = sample?.display_srgb ?? [0, 0, 0];
    return `rgb(${r} ${g} ${b})`;
  }

  function ramp(stops) {
    if (!Array.isArray(stops) || stops.length < 2) return undefined;
    const last = stops.length - 1;
    const parts = stops.map(([r, g, b], index) => `rgb(${r} ${g} ${b}) ${((index / last) * 100).toFixed(2)}%`);
    return `linear-gradient(90deg, ${parts.join(', ')})`;
  }

  function spec(control) {
    const sampleId = selected?.id;
    const toUi = control.toUi ?? ((value) => value);
    const fromUi = control.fromUi ?? ((value) => value);
    return {
      labelKey: `manualEdit.masks.pointColor.${control.field}`,
      min: control.min,
      max: control.max,
      step: 1,
      defaultValue: 0,
      suffix: control.suffix ?? '',
      rangeRamp: control.ramp ? ramp(chart?.[control.ramp]) : undefined,
      read: (state) => {
        const value = findSample(state, sampleId)?.[control.field];
        return Number.isFinite(value) ? Math.round(toUi(value)) : undefined;
      },
      commit: (value) => patchSample(sampleId, { [control.field]: fromUi(value) }),
    };
  }

  function plainSpec(field, defaultValue) {
    const sampleId = selected?.id;
    return {
      labelKey: `manualEdit.masks.pointColor.${field}`,
      min: 0,
      max: 100,
      step: 1,
      defaultValue,
      read: (state) => findSample(state, sampleId)?.[field],
      commit: (value) => patchSample(sampleId, { [field]: value }),
    };
  }

  const wantChart = follower(
    (sample) => pointColorChart(sample),
    (value, job) => {
      if (value && job.input.id === selected?.id) chart = value;
    },
  );
  const wantPlanes = follower(
    (sample) => pointColorField(sample),
    (value, job) => {
      if (value && job.input.id === selected?.id) planes = value;
    },
  );
  const wantRange = follower(
    ({ maskId: requestMask, sample, state }) => pointColorRangeMap(requestMask, sample, state),
    (value, job, latest, error) => {
      if (!wantRange.current()) return;
      if (error) {
        setPointColorRange(null);
        return;
      }
      if (value && (latest || job.input.sample.id === selected?.id)) {
        setPointColorRange({
          maskId: job.input.maskId,
          global: job.input.maskId === null,
          sampleId: job.input.sample.id,
          ...value,
        });
      }
    },
  );

  let charted = '';
  $effect(() => {
    const sample = selected;
    if ((sample?.id ?? '') !== charted) {
      charted = sample?.id ?? '';
      chart = null;
      planes = null;
    }
    if (!sample) {
      chart = null;
      planes = null;
      wantChart('');
      wantPlanes('');
      return;
    }
    const { id: _id, enabled: _enabled, skin_tone: _skin, ...shape } = sample;
    wantChart(JSON.stringify(shape), sample);
    wantPlanes(JSON.stringify([sample.sample_rgb, sample.display_srgb, sample.range, sample.bars]), sample);
  });

  // The range view tracks what the operator measures (edit before the seam,
  // mask selection, sample colour and Range), not the corrections.
  const rangeWanted = $derived((rangeShown || rangeHold) && !!selected && !!adjustments);
  const rangeKey = $derived.by(() => {
    if (!rangeWanted) return '';
    const state = manualEdit.getState();
    const own = mask ? maskData(findMask(adjustments.masks ?? [], id)) : null;
    return JSON.stringify([
      photoPath,
      id,
      selected.id,
      selected.sample_rgb,
      selected.range,
      selected.bars,
      { ...own, adjustments: own?.adjustments?.selection_refinement },
      { ...adjustments, masks: null, native_point_colors: mask ? adjustments.native_point_colors : null },
      state.lrSeamV1,
      state.cropTool,
    ]);
  });
  $effect(() => {
    const key = rangeKey;
    if (!key) {
      wantRange('');
      setPointColorRange(null);
      return;
    }
    wantRange(key, { maskId: id, sample: selected, state: manualEdit.getState() });
  });

  onDestroy(() => {
    requestSerial += 1;
    cancelPointColorRequest(manualEdit);
    wantRange('');
    setPointColorRange(null);
    endGesture();
  });

  async function pickAt(point, mode, targetId) {
    const request = ++requestSerial;
    const requestMask = id;
    const requestPhoto = photoPath;
    try {
      // Coordinates stay in final-display space. Rust inverts crop,
      // homography, flips and EXIF against the exact pre-mask render seam.
      await requestPointColor(
        manualEdit,
        async (state) => {
          const [result, shown] = await Promise.all([
            pickNativePointColor(point.x, point.y, requestMask, state),
            displayedColor(point, state.photoPath),
          ]);
          return { ...result, shown };
        },
        (result) => {
          if (
            request !== requestSerial ||
            requestMask !== id ||
            requestPhoto !== photoPath ||
            !Array.isArray(result?.sampleRgb) ||
            !Array.isArray(result?.displaySrgb)
          ) return;
          const picked = { sample_rgb: result.sampleRgb, display_srgb: result.shown ?? result.displaySrgb };
          const target = samples.find((sample) => sample.id === targetId);
          if (mode === 'replace' && target) {
            // A new colour keeps the sample's bars; one without any gets them.
            selectedId = targetId;
            patchSample(targetId, target.bars ? picked : { ...picked, bars: result.bars });
            return;
          }
          const sample = { id: crypto.randomUUID(), enabled: true, ...picked, ...NEUTRAL, range: 50, bars: result.bars };
          selectedId = sample.id;
          replace([...samples, sample]);
        },
      );
    } catch (error) {
      if (request === requestSerial) showToast(String(error), 'error');
    }
  }

  $effect(() => {
    const armed = picking;
    if (!armed) return;
    const { mode, targetId } = armed;
    if ((mask && !id) || !photoPath || loading || !document.getElementById('me-svelte-preview-image')) {
      picking = null;
      return;
    }
    // The teardown only drops the listeners: it reads the state of its own
    // run, and a commit already owns its request.
    return beginViewerPick({
      mode: 'point-color',
      onCommit: (point) => {
        picking = null;
        void pickAt(point, mode, targetId);
      },
      onCancel: (event) => {
        cancelledBy = { event, mode };
        requestSerial += 1;
        cancelPointColorRequest(manualEdit);
        picking = null;
      },
    });
  });

  // A click on a pick button while armed reaches the session first and
  // disarms it; that same click must not arm the same mode again.
  let cancelledBy = null;
  function togglePick(event, mode) {
    if (cancelledBy?.event === event && cancelledBy.mode === mode) return;
    picking = picking?.mode === mode ? null : { mode, targetId: selected?.id };
  }

  // One undo step per drag, under the field the samples live in.
  const historyKey = $derived(mask ? 'masks' : 'native_point_colors');

  function beginGesture(pointerId) {
    endGesture();
    gesture = { pointerId, key: historyKey };
    manualEdit.beginAdjustmentHistoryGesture(gesture.key);
    beginDevelopDrag(pointerId, 'native_point_colors');
  }

  function endGesture() {
    if (gesture === null) return;
    const { pointerId, key } = gesture;
    gesture = null;
    manualEdit.endAdjustmentHistoryGesture(key);
    endDevelopDrag(pointerId);
  }

  function chipKey(event, sample) {
    const index = samples.indexOf(sample);
    if (event.key === 'Delete' || event.key === 'Backspace') {
      // The mask stack deletes the whole mask on these keys.
      event.preventDefault();
      event.stopPropagation();
      removeSample(sample.id);
    } else if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
      event.preventDefault();
      const next = samples[index + (event.key === 'ArrowLeft' ? -1 : 1)];
      if (next) selectedId = next.id;
    }
  }

  const neutral = $derived(
    !!selected && Object.entries(NEUTRAL).every(([field, value]) => selected[field] === value),
  );
</script>

<svelte:window onpointerup={() => (rangeHold = false)} onblur={() => (rangeHold = false)} />

{#if mask}
  <Subsection labelKey="manualEdit.masks.pointColor.title" />
{/if}
<div class="pc" class:pc-panel={!mask}>
  <div class="pc-toolbar">
    <button
      type="button"
      class="pc-tool pc-tool-pick"
      class:active={picking?.mode === 'add'}
      disabled={!canPick}
      aria-pressed={picking?.mode === 'add'}
      aria-label={t('manualEdit.masks.pointColor.add')}
      title={t('manualEdit.masks.pointColor.add')}
      onclick={(event) => togglePick(event, 'add')}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <circle cx="8" cy="8" r="4.6" />
        <path d="M8 1.5v2.2M8 12.3v2.2M1.5 8h2.2M12.3 8h2.2" />
        <circle cx="8" cy="8" r="1" fill="currentColor" stroke="none" />
      </svg>
    </button>
    {#if samples.length}
      <div class="pc-chips" role="listbox" aria-label={t('manualEdit.masks.pointColor.samples')}>
        {#each samples as sample, index (sample.id)}
          <button
            type="button"
            role="option"
            class="pc-chip"
            class:selected={selected?.id === sample.id}
            class:off={!sample.enabled}
            aria-selected={selected?.id === sample.id}
            aria-label={t('manualEdit.masks.pointColor.sample', { number: index + 1 })}
            style:--chip={swatch(sample)}
            onclick={() => (selectedId = sample.id)}
            onkeydown={(event) => chipKey(event, sample)}
          ></button>
        {/each}
      </div>
    {:else}
      <span class="pc-empty">{picking ? t('manualEdit.masks.pointColor.picking') : t('manualEdit.masks.pointColor.add')}</span>
    {/if}
    {#if selected}
      <div class="pc-actions">
        <button
          type="button"
          class="pc-tool"
          class:active={picking?.mode === 'replace'}
          disabled={!canPick}
          aria-pressed={picking?.mode === 'replace'}
          aria-label={t('manualEdit.masks.pointColor.replace')}
          title={t('manualEdit.masks.pointColor.replace')}
          onclick={(event) => togglePick(event, 'replace')}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <circle cx="8" cy="8" r="4.6" />
            <path d="M8 1.5v3M8 11.5v3M1.5 8h3M11.5 8h3" />
          </svg>
        </button>
        <button
          type="button"
          class="pc-tool"
          class:is-off={!selected.enabled}
          aria-pressed={!selected.enabled}
          aria-label={t('manualEdit.masks.pointColor.toggle')}
          title={t('manualEdit.masks.pointColor.toggle')}
          onclick={() => patchSample(selected.id, { enabled: !selected.enabled })}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <circle cx="8" cy="8" r="5.5" />
            {#if selected.enabled}<path d="M5.6 8.2 7.3 9.9l3.1-3.6" />{:else}<path d="M4.2 11.8 11.8 4.2" />{/if}
          </svg>
        </button>
        <button
          type="button"
          class="pc-tool"
          disabled={neutral}
          aria-label={t('manualEdit.masks.pointColor.reset')}
          onclick={() => patchSample(selected.id, NEUTRAL)}
        >
          <svg viewBox="0 0 20 20" aria-hidden="true">
            <path d="M3.5 10 A6.5 6.5 0 0 1 15.5 5.5" />
            <polyline points="15.5,2 15.5,5.5 12,5.5" />
            <path d="M16.5 10 A6.5 6.5 0 0 1 4.5 14.5" />
            <polyline points="4.5,18 4.5,14.5 8,14.5" />
          </svg>
        </button>
        <button
          type="button"
          class="pc-tool"
          aria-label={t('manualEdit.masks.pointColor.remove')}
          onclick={() => removeSample(selected.id)}
        ><MenuIcon name="remove" size={14} /></button>
      </div>
    {/if}
  </div>

  {#if selected}
    {#key selected.id}
      <PointColorField
        {chart}
        {planes}
        hue={selected.hue}
        saturation={selected.saturation}
        brightness={selected.brightness}
        disabled={!selected.enabled}
        oncommit={(patch) => patchSample(selected.id, patch)}
        ongesture={(active, pointerId) => (active ? beginGesture(pointerId) : endGesture())}
      />
      <div class="pc-sliders" class:off={!selected.enabled}>
        {#each CONTROLS.filter((control) => !control.legacy || selected.variance) as control (control.field)}
          <Slider spec={spec(control)} variant="develop" density="spacious" />
        {/each}
      </div>
      <Subsection labelKey="manualEdit.masks.pointColor.selection">
        {#snippet trailing()}
          <button
            type="button"
            class="pc-show"
            class:active={rangeShown}
            aria-pressed={rangeShown}
            onclick={() => (rangeShown = !rangeShown)}
          >
            <MenuIcon name="view" size={14} />
            {t('manualEdit.masks.pointColor.showRange')}
          </button>
        {/snippet}
      </Subsection>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="pc-range" onpointerdown={() => (rangeHold = true)}>
        <Slider spec={plainSpec('range', 50)} variant="develop" density="spacious" />
        <PointColorBars
          {chart}
          bars={selected.bars}
          disabled={!selected.enabled}
          oncommit={(bars) => patchSample(selected.id, { bars })}
          ongesture={(active, pointerId) => (active ? beginGesture(pointerId) : endGesture())}
        />
      </div>
      {#if mask}
        <Slider spec={plainSpec('skin_tone', 0)} variant="develop" density="spacious" />
        <SkinToneStatus maskId={id} sampleId={selected.id} />
      {/if}
    {/key}
  {/if}
</div>

<style>
  .pc {
    display: grid;
    gap: var(--space-xs);
  }
  .pc-panel {
    padding: var(--space-2xs) var(--space-sm) var(--space-xs);
  }
  .pc-toolbar {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    min-height: var(--space-xl);
  }
  .pc-tool {
    display: grid;
    flex: none;
    place-items: center;
    width: calc(var(--space-lg) + 2px);
    height: calc(var(--space-lg) + 2px);
    padding: 0;
    color: var(--text-muted);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
  }
  .pc-tool:hover:not(:disabled),
  .pc-tool:focus-visible {
    color: var(--text-bright);
    border-color: var(--border-light);
  }
  .pc-tool.active {
    color: var(--primary);
    border-color: var(--primary);
  }
  .pc-tool.is-off {
    color: var(--text-bright);
    border-color: var(--border-light);
  }
  .pc-tool:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .pc-tool svg {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .pc-tool-pick {
    width: var(--space-xl);
    height: var(--space-xl);
    color: var(--text-bright);
    border-color: var(--border-light);
    border-radius: 50%;
  }
  .pc-chips {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
  }
  .pc-chip {
    position: relative;
    width: calc(var(--space-lg) - 2px);
    height: calc(var(--space-lg) - 2px);
    padding: 0;
    background: var(--chip);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--text-bright) 12%, transparent);
    cursor: pointer;
    transition:
      transform var(--dur-press) var(--ease-out),
      box-shadow var(--dur-fast) var(--ease-hover);
  }
  .pc-chip:hover {
    transform: translateY(-1px);
  }
  .pc-chip.selected {
    box-shadow:
      0 0 0 1px var(--bg-elevated),
      0 0 0 2px var(--text-bright);
  }
  .pc-chip:focus-visible {
    outline: none;
    box-shadow:
      var(--focus-ring),
      inset 0 0 0 1px color-mix(in srgb, var(--text-bright) 12%, transparent);
  }
  .pc-chip.off {
    background:
      linear-gradient(135deg, transparent 46%, var(--text-muted) 47%, var(--text-muted) 53%, transparent 54%),
      color-mix(in srgb, var(--chip) 30%, var(--bg-input));
  }
  .pc-empty {
    flex: 1;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }
  .pc-actions {
    display: flex;
    flex: none;
    gap: var(--space-3xs);
    margin-left: auto;
  }
  .pc-sliders {
    display: grid;
    gap: var(--space-3xs);
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .pc-sliders :global(.me-slider) {
    --me-label-w: min(18.5ch, 46%);
  }
  .pc-sliders.off {
    opacity: 0.4;
  }
  .pc-show {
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
  .pc-show:hover,
  .pc-show:focus-visible {
    color: var(--text-bright);
    border-color: var(--border-light);
  }
  .pc-show.active {
    color: var(--text-bright);
    border-color: var(--text-muted);
  }
  :global(.manual-edit-preview-image.viewer-picking) {
    cursor: crosshair;
  }
</style>
