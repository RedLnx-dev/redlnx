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
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';
  import { createParametricCurve, parametricCurvePath, sampleParametricCurve, zoneBands } from './lib/parametric-curve.js';
  import { t } from './lib/i18n.js';

  let { svg, sliders, splits, hoverZone = null } = $props();

  const VIEW = 256;
  const STRIP = 14;
  const RANGE = 100;
  const MIN_GAP = 1;
  const ZONE_RANGE = 100;
  const POINT_R = 4;

  let activeIndex = $state(null);
  let hoverIndex = $state(null);
  let localValues = $state(null);
  let dragZone = $state(null);
  let zoneHoverLocal = $state(null);
  let zoneDragStartY = 0;
  let dragPointerId = null;
  let zoneDragPointerId = null;
  let zoneDragStartValue = 0;
  let lastPhoto;

  const sliderValues = $derived(
    Object.fromEntries(
      sliders.map((spec) => [spec.zone, Number(readPath($manualEditStore?.adjustments, spec.path) ?? spec.defaultValue)]),
    ),
  );
  const storedValues = $derived(
    splits.map((spec) => Number(readPath($manualEditStore?.adjustments, spec.path) ?? spec.defaultValue)),
  );
  const photoPath = $derived($manualEditStore?.photoPath);
  const values = $derived(localValues ?? protectSplits(storedValues));
  const curvePath = $derived(parametricCurvePath(sliderValues, values, VIEW));
  const bands = $derived(zoneBands(values));
  const zonePoints = $derived(
    sliders.map((spec) => {
      const [start, end] = bands[spec.zone];
      const x = (start + end) / 2;
      const y = sampleParametricCurve(sliderValues, values, x);
      return { zone: spec.zone, spec, x: x * VIEW, y: (1 - y) * VIEW, bandStart: start * VIEW, bandEnd: end * VIEW };
    }),
  );
  const splitFocus = $derived(activeIndex ?? hoverIndex);
  const focusZone = $derived(dragZone ?? zoneHoverLocal ?? hoverZone);
  // How far the focused region can travel: the same curve function sampled with
  // that region's slider pinned to each end of its range, everything else held.
  // Exact, not an approximation - the handle must never claim room it lacks.
  const envelope = $derived.by(() => {
    if (!focusZone) return null;
    const top = { ...sliderValues, [focusZone]: ZONE_RANGE };
    const bottom = { ...sliderValues, [focusZone]: -ZONE_RANGE };
    const sampleTop = createParametricCurve(top, values);
    const sampleBottom = createParametricCurve(bottom, values);
    const steps = 128;
    let forward = '';
    const back = [];
    for (let step = 0; step <= steps; step++) {
      const x = step / steps;
      const px = (x * VIEW).toFixed(2);
      forward += `${step === 0 ? 'M' : ' L'} ${px} ${((1 - sampleTop(x)) * VIEW).toFixed(2)}`;
      back.push(`L ${px} ${((1 - sampleBottom(x)) * VIEW).toFixed(2)}`);
    }
    return `${forward} ${back.reverse().join(' ')} Z`;
  });
  const readout = $derived(
    focusZone
      ? `${t(sliders.find((spec) => spec.zone === focusZone).labelKey)} ${sliderValues[focusZone]}`
      : null,
  );
  const shadeBand = $derived.by(() => {
    if (splitFocus != null) {
      const low = splitFocus === 0 ? 0 : values[splitFocus - 1] / RANGE;
      const high = splitFocus === values.length - 1 ? 1 : values[splitFocus + 1] / RANGE;
      return [low, high];
    }
    return focusZone ? bands[focusZone] : null;
  });

  $effect(() => {
    const photo = photoPath;
    if (lastPhoto !== undefined && photo !== lastPhoto) {
      activeIndex = null;
      localValues = null;
    }
    lastPhoto = photo;
  });

  $effect(() => {
    if (activeIndex === null && localValues && sameValues(localValues, protectSplits(storedValues))) {
      localValues = null;
    }
  });

  function readPath(obj, path) {
    return path.split('.').reduce((value, key) => (value == null ? value : value[key]), obj);
  }

  function protectSplits(raw) {
    const last = raw.length - 1;
    const protectedValues = raw.map((value, index) =>
      clamp(
        Number.isFinite(value) ? value : splits[index].defaultValue,
        index * MIN_GAP,
        RANGE - (last - index) * MIN_GAP,
      ),
    );
    for (let index = 1; index < protectedValues.length; index++) {
      protectedValues[index] = Math.max(protectedValues[index], protectedValues[index - 1] + MIN_GAP);
    }
    for (let index = protectedValues.length - 2; index >= 0; index--) {
      protectedValues[index] = Math.min(protectedValues[index], protectedValues[index + 1] - MIN_GAP);
    }
    return protectedValues;
  }

  function pointerValue(event) {
    const bounds = svg.getBoundingClientRect();
    return clamp(((event.clientX - bounds.left) / bounds.width) * RANGE, 0, RANGE);
  }

  function resetCurve(event) {
    event.preventDefault();
    event.stopPropagation();
    localValues = null;
    manualEdit.setAdjustmentsPaths(
      [
        ...sliders.map((spec) => [spec.path, spec.defaultValue]),
        ...splits.map((spec) => [spec.path, spec.defaultValue]),
      ],
      sliders[0]?.path ?? 'tone_curve_settings.parametric',
    );
  }

  function resetSplits(event) {
    event.preventDefault();
    event.stopPropagation();
    localValues = null;
    manualEdit.setAdjustmentsPaths(
      splits.map((spec) => [spec.path, spec.defaultValue]),
      splits[0]?.path ?? 'tone_curve_settings.parametric',
    );
  }

  function beginDrag(event, index) {
    event.stopPropagation();
    if (event.detail >= 2) {
      resetSplits(event);
      return;
    }
    activeIndex = index;
    localValues = [...values];
    dragPointerId = event.pointerId;
    event.currentTarget.setPointerCapture?.(event.pointerId);
    manualEdit.beginAdjustmentHistoryGesture(splits[index].path);
    beginDevelopDrag(event.pointerId, splits[index].path);
    moveTo(pointerValue(event));
  }

  function moveDrag(event) {
    if (activeIndex === null || event.pointerId !== dragPointerId) return;
    moveTo(pointerValue(event));
  }

  function moveTo(rawValue) {
    const next = [...(localValues ?? values)];
    const low = activeIndex === 0 ? 0 : next[activeIndex - 1] + MIN_GAP;
    const high = activeIndex === next.length - 1 ? RANGE : next[activeIndex + 1] - MIN_GAP;
    next[activeIndex] = Math.round(clamp(rawValue, low, high));
    localValues = next;
    manualEdit.setAdjustmentsPath(splits[activeIndex].path, next[activeIndex]);
  }

  function endDrag(event) {
    if (activeIndex === null || (event?.pointerId != null && event.pointerId !== dragPointerId)) return;
    const path = splits[activeIndex].path;
    const pointerId = dragPointerId;
    activeIndex = null;
    dragPointerId = null;
    const target = event?.currentTarget;
    if (event?.pointerId != null && target?.hasPointerCapture?.(event.pointerId)) {
      target.releasePointerCapture(event.pointerId);
    }
    manualEdit.endAdjustmentHistoryGesture(path);
    endDevelopDrag(pointerId);
  }

  function handleKey(event, index) {
    const direction = event.key === 'ArrowLeft' || event.key === 'ArrowDown' ? -1 : event.key === 'ArrowRight' || event.key === 'ArrowUp' ? 1 : 0;
    if (direction === 0 && event.key !== 'Home' && event.key !== 'End') return;
    event.preventDefault();
    activeIndex = index;
    localValues = [...values];
    const target = event.key === 'Home' ? 0 : event.key === 'End' ? RANGE : values[index] + direction;
    moveTo(target);
    activeIndex = null;
  }

  function splitX(value) {
    return (value / RANGE) * VIEW;
  }

  function trianglePath(value) {
    const x = splitX(value);
    return `M ${x} ${VIEW + 3} L ${x - 4} ${VIEW + STRIP - 2} L ${x + 4} ${VIEW + STRIP - 2} Z`;
  }

  function beginZoneDrag(event, zone) {
    event.stopPropagation();
    if (event.detail >= 2) {
      resetCurve(event);
      return;
    }
    dragZone = zone;
    zoneDragStartY = event.clientY;
    zoneDragStartValue = sliderValues[zone];
    zoneDragPointerId = event.pointerId;
    event.currentTarget.setPointerCapture?.(event.pointerId);
    const path = zonePath(zone);
    if (path) {
      manualEdit.beginAdjustmentHistoryGesture(path);
      beginDevelopDrag(event.pointerId, path);
    }
  }

  function moveZoneDrag(event) {
    if (dragZone === null || event.pointerId !== zoneDragPointerId) return;
    const dy = event.clientY - zoneDragStartY;
    const graphHeight = svg.getBoundingClientRect().height * VIEW / (VIEW + STRIP);
    const delta = -(dy / Math.max(1, graphHeight)) * 200;
    commitZone(dragZone, zoneDragStartValue + delta);
  }

  function endZoneDrag(event) {
    if (dragZone === null || (event?.pointerId != null && event.pointerId !== zoneDragPointerId)) return;
    const path = zonePath(dragZone);
    const pointerId = zoneDragPointerId;
    const target = event?.currentTarget;
    if (event?.pointerId != null && target?.hasPointerCapture?.(event.pointerId)) {
      target.releasePointerCapture(event.pointerId);
    }
    dragZone = null;
    zoneDragPointerId = null;
    if (path) {
      manualEdit.endAdjustmentHistoryGesture(path);
      endDevelopDrag(pointerId);
    }
  }

  function handleZoneKey(event, zone) {
    const direction = event.key === 'ArrowDown' ? -1 : event.key === 'ArrowUp' ? 1 : 0;
    if (direction === 0 && event.key !== 'Home' && event.key !== 'End') return;
    event.preventDefault();
    const current = sliderValues[zone];
    const target = event.key === 'Home' ? -ZONE_RANGE : event.key === 'End' ? ZONE_RANGE : current + direction;
    commitZone(zone, target);
  }
  function finishGestures() {
    endDrag();
    endZoneDrag();
  }
  onDestroy(finishGestures);

  function zonePath(zone) {
    return sliders.find((entry) => entry.zone === zone)?.path ?? null;
  }

  function commitZone(zone, rawValue) {
    const spec = sliders.find((entry) => entry.zone === zone);
    if (!spec) return;
    const next = Math.round(clamp(rawValue, -ZONE_RANGE, ZONE_RANGE));
    manualEdit.setAdjustmentsPath(spec.path, next);
  }

  function sameValues(left, right) {
    return left.length === right.length && left.every((value, index) => value === right[index]);
  }

</script>

<svelte:window onblur={finishGestures} />

{#if shadeBand}
  <rect
    class="pc-shade"
    x={(shadeBand[0] * VIEW).toFixed(2)}
    y="0"
    width={((shadeBand[1] - shadeBand[0]) * VIEW).toFixed(2)}
    height={VIEW}
  />
{/if}
{#if envelope}
  <path class="pc-envelope" d={envelope} />
{/if}
<path class="pc-line" d={curvePath} />
<line class="pc-axis" x1="0" y1={VIEW} x2={VIEW} y2={VIEW} />
{#if readout}
  <text class="pc-readout" x="6" y={VIEW - 6}>{readout}</text>
{/if}
{#each zonePoints as point (point.zone)}
  <g
    class="pc-zone"
    class:active={dragZone === point.zone}
    role="slider"
    tabindex="0"
    aria-label={t(point.spec.labelKey)}
    aria-valuemin={-ZONE_RANGE}
    aria-valuemax={ZONE_RANGE}
    aria-valuenow={sliderValues[point.zone]}
    onpointerdown={(event) => beginZoneDrag(event, point.zone)}
    onpointermove={moveZoneDrag}
    onpointerup={endZoneDrag}
    onpointercancel={endZoneDrag}
    onlostpointercapture={endZoneDrag}
    onpointerenter={() => (zoneHoverLocal = point.zone)}
    onpointerleave={() => (zoneHoverLocal = null)}
    onfocus={() => (zoneHoverLocal = point.zone)}
    onblur={() => (zoneHoverLocal = null)}
    onkeydown={(event) => handleZoneKey(event, point.zone)}
  >
    <rect class="pc-zone-hit" x={point.bandStart} y="0" width={point.bandEnd - point.bandStart} height={VIEW} />
    {#if focusZone === point.zone}
      <circle class="pc-point" cx={point.x} cy={point.y} r={POINT_R} />
    {/if}
  </g>
{/each}
{#each splits as spec, index (spec.path)}
  <g
    class="pc-handle"
    class:active={activeIndex === index}
    role="slider"
    tabindex="0"
    aria-label={t(spec.labelKey)}
    aria-valuemin={index === 0 ? 0 : values[index - 1] + MIN_GAP}
    aria-valuemax={index === values.length - 1 ? RANGE : values[index + 1] - MIN_GAP}
    aria-valuenow={values[index]}
    onpointerdown={(event) => beginDrag(event, index)}
    onpointermove={moveDrag}
    onpointerup={endDrag}
    onpointercancel={endDrag}
    onlostpointercapture={endDrag}
    onpointerenter={() => (hoverIndex = index)}
    onpointerleave={() => (hoverIndex = null)}
    onfocus={() => (hoverIndex = index)}
    onblur={() => (hoverIndex = null)}
    onkeydown={(event) => handleKey(event, index)}
  >
    <rect class="pc-hit" x={splitX(values[index]) - 6} y={VIEW} width="12" height={STRIP} />
    <path class="pc-marker" d={trianglePath(values[index])} />
  </g>
{/each}

<style>
  .pc-shade {
    fill: var(--tone-zone-shade);
    pointer-events: none;
  }
  .pc-envelope {
    fill: var(--tone-zone-envelope);
    pointer-events: none;
  }
  .pc-readout {
    fill: var(--text-muted);
    font-size: var(--fs-3xs);
    pointer-events: none;
  }
  .pc-line {
    fill: none;
    stroke: var(--text);
    stroke-width: 1.5;
    pointer-events: none;
  }
  .pc-axis {
    stroke: var(--border);
    stroke-width: 1;
  }
  .pc-hit {
    fill: transparent;
    cursor: ew-resize;
  }
  .pc-marker {
    fill: var(--text-muted);
    stroke: var(--bg-input);
    stroke-width: 1;
  }
  .pc-handle.active .pc-marker,
  .pc-handle:focus .pc-marker,
  .pc-handle:hover .pc-marker {
    fill: var(--primary);
  }
  .pc-handle:focus {
    outline: none;
  }
  .pc-zone-hit {
    fill: transparent;
    cursor: ns-resize;
  }
  .pc-point {
    fill: var(--bg-input);
    stroke: var(--text);
    stroke-width: 1.5;
  }
  .pc-zone.active .pc-point,
  .pc-zone:focus .pc-point,
  .pc-zone:hover .pc-point {
    stroke: var(--primary);
  }
  .pc-zone:focus {
    outline: none;
  }
</style>
