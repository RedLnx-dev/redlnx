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
  // Chroma by tone: the EV axis the zones act on, with the photo's own share
  // of each EV behind it. A zone is a bump: drag it sideways to move it, up
  // or down to add or take chroma; its edges set the plateau and the
  // transition. The curve drawn is the render's own sum of the zones (Rust),
  // so overlapping zones read as they blend.
  import { clampNumber as clamp } from '../../shared/utils.js';
  import { onDestroy, onMount } from 'svelte';
  import Slider from './Slider.svelte';
  import MenuIcon from './atoms/MenuIcon.svelte';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';
  import { tonalZoneHistogram, tonalZoneProfile } from '../../features/manual-edit/api.js';
  import { onSettledFrame } from '../../features/manual-edit/renderSession.js';
  import { t } from './lib/i18n.js';

  let { visible = true } = $props();
  let intersecting = $state(false);
  let settledFrame = $state(null);
  const active = $derived(visible && intersecting && !!photoPath);

  const EV_MIN = -8;
  const EV_MAX = 2.5;
  const MAX_ZONES = 8;
  const MIN_HALF_WIDTH = 0.05;
  const MAX_HALF_WIDTH = 8;
  const MAX_TRANSITION = 4;
  const DEFAULT_ZONE = { center_ev: -3, half_width_ev: 0.8, transition_ev: 0.8, chroma: 0 };
  const AXIS_TICKS = [EV_MIN, -6, -4, -2, 0, EV_MAX];
  // Plot units: x is EV mapped to 0..1000, y is amount -1..1 mapped to 0..100
  // with headroom so a full bump keeps its outline inside the box.
  const W = 1000;
  const H = 100;
  const PAD = 8;
  const FINE_SCALE = 0.3;

  const zones = $derived($manualEditStore?.adjustments?.tonal_zones?.zones ?? []);
  const photoPath = $derived($manualEditStore?.photoPath);
  let selectedId = $state(null);
  const selected = $derived(zones.find((zone) => zone.id === selectedId) ?? zones[0] ?? null);
  const selectedIndex = $derived(zones.findIndex((zone) => zone.id === selected?.id));
  let profile = $state(null);
  let histogram = $state([]);
  let plot = $state(null);
  let drag = $state(null);

  const x = (ev) => ((ev - EV_MIN) / (EV_MAX - EV_MIN)) * W;
  const evAt = (fraction) => EV_MIN + fraction * (EV_MAX - EV_MIN);
  const y = (amount) => H / 2 - amount * (H / 2 - PAD);
  const amountAt = (fraction) => (H / 2 - fraction * H) / (H / 2 - PAD);
  const formatEv = (ev) => `${ev > 0 ? '+' : ev < 0 ? '−' : ''}${Math.abs(ev).toFixed(1)}`;
  const tickLabel = (ev) => `${ev > 0 ? '+' : ev < 0 ? '−' : ''}${Math.abs(ev)}`;

  // The render's own curve for the current set: cheap, so it follows drags.
  let profileSerial = 0;
  $effect(() => {
    const set = { version: 1, zones };
    const request = ++profileSerial;
    if (!active) return;
    tonalZoneProfile(set)
      .then((value) => {
        if (request === profileSerial) profile = value;
      })
      .catch(() => {
        if (request === profileSerial) profile = null;
      });
  });

  onMount(() => {
    const observer = new IntersectionObserver(([entry]) => { intersecting = entry.isIntersecting; });
    observer.observe(plot);
    const off = onSettledFrame((frame) => { settledFrame = frame; });
    return () => { observer.disconnect(); off(); };
  });

  $effect(() => { photoPath; histogram = []; });

  // A settled frame supplies the checkpoint; reopening a visible graph may
  // reuse it, but an empty answer never starts a polling loop.
  let histogramSerial = 0;
  $effect(() => {
    const request = ++histogramSerial;
    if (!active || settledFrame?.photoId !== photoPath) return;
    tonalZoneHistogram()
      .then((value) => {
        if (request === histogramSerial && Array.isArray(value)) histogram = value;
      })
      .catch(() => {});
    return () => { histogramSerial += 1; };
  });

  function pathOf(values, mapY) {
    if (!values?.length) return '';
    const step = W / (values.length - 1);
    return values.map((value, index) => `${index ? 'L' : 'M'}${(index * step).toFixed(1)} ${mapY(value).toFixed(2)}`).join('');
  }

  const histogramPath = $derived.by(() => {
    if (!histogram.length) return '';
    const peak = Math.max(...histogram.map(Math.sqrt), 1e-6);
    const line = pathOf(histogram, (value) => H - (Math.sqrt(value) / peak) * (H - PAD));
    return `${line}L${W} ${H}L0 ${H}Z`;
  });
  const curvePath = $derived(
    profile?.amount?.some((value) => Math.abs(value) > 1e-4) ? pathOf(profile.amount, y) : '',
  );
  const areaPath = $derived(curvePath ? `${curvePath}L${W} ${H / 2}L0 ${H / 2}Z` : '');
  const footprintPath = $derived.by(() => {
    const weights = profile?.footprints?.[selectedIndex];
    if (!weights || !selected) return '';
    const amount = Math.abs(selected.chroma) > 0.02 ? selected.chroma : 0.5;
    return pathOf(weights, (weight) => y(weight * amount));
  });

  function write(nextZones) {
    manualEdit.setAdjustmentField('tonal_zones', { version: 1, zones: nextZones }, 'tonal_zones');
  }
  function patchZone(id, patch) {
    const current = manualEdit.getState()?.adjustments?.tonal_zones?.zones ?? [];
    write(current.map((zone) => (zone.id === id ? { ...zone, ...patch } : zone)));
  }
  function addZone(center = null, chroma = 0) {
    if (zones.length >= MAX_ZONES) return;
    const id = zones.reduce((max, zone) => Math.max(max, zone.id), 0) + 1;
    const last = zones.at(-1)?.center_ev;
    const at = center ?? (last === undefined ? DEFAULT_ZONE.center_ev : clamp(last + 2.5, EV_MIN, EV_MAX));
    write([...zones, { ...DEFAULT_ZONE, id, enabled: true, center_ev: at, chroma }]);
    selectedId = id;
  }
  function removeZone(id) {
    const index = zones.findIndex((zone) => zone.id === id);
    const next = zones.filter((zone) => zone.id !== id);
    write(next);
    selectedId = next[Math.min(index, next.length - 1)]?.id ?? null;
  }

  function fraction(event) {
    const rect = plot.getBoundingClientRect();
    return {
      x: clamp((event.clientX - rect.left) / rect.width, 0, 1),
      y: clamp((event.clientY - rect.top) / rect.height, 0, 1),
      width: rect.width,
      height: rect.height,
    };
  }

  // The zone under the pointer: the one whose footprint is strongest there.
  function zoneAt(ev) {
    let best = null;
    let bestWeight = 0.05;
    zones.forEach((zone, index) => {
      const weights = profile?.footprints?.[index];
      if (!weights) return;
      const at = Math.round(((ev - EV_MIN) / (EV_MAX - EV_MIN)) * (weights.length - 1));
      const weight = weights[clamp(at, 0, weights.length - 1)] ?? 0;
      if (weight > bestWeight) {
        best = zone;
        bestWeight = weight;
      }
    });
    return best;
  }

  function begin(event, mode, zone) {
    if (drag || (event.button !== 0 && event.button !== undefined) || !zone) return;
    event.stopPropagation();
    const point = fraction(event);
    selectedId = zone.id;
    drag = { mode, pointerId: event.pointerId, startX: event.clientX, startY: event.clientY, point, zone: { ...zone } };
    plot.setPointerCapture?.(event.pointerId);
    manualEdit.beginAdjustmentHistoryGesture('tonal_zones');
    beginDevelopDrag(event.pointerId, 'tonal_zones');
  }

  function plotDown(event) {
    const zone = zoneAt(evAt(fraction(event).x));
    if (zone) begin(event, 'body', zone);
  }

  function move(event) {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const scale = event.shiftKey ? FINE_SCALE : 1;
    const { width, height } = drag.point;
    const deltaEv = ((event.clientX - drag.startX) / width) * (EV_MAX - EV_MIN) * scale;
    const deltaAmount = (-(event.clientY - drag.startY) / height) * (H / (H / 2 - PAD)) * scale;
    const base = drag.zone;
    if (drag.mode === 'body') {
      patchZone(base.id, {
        center_ev: clamp(base.center_ev + deltaEv, EV_MIN, EV_MAX),
        chroma: clamp(base.chroma + deltaAmount, -1, 1),
      });
    } else if (drag.mode === 'width-left' || drag.mode === 'width-right') {
      const sign = drag.mode === 'width-left' ? -1 : 1;
      patchZone(base.id, { half_width_ev: clamp(base.half_width_ev + sign * deltaEv, MIN_HALF_WIDTH, MAX_HALF_WIDTH) });
    } else {
      const sign = drag.mode === 'transition-left' ? -1 : 1;
      patchZone(base.id, { transition_ev: clamp(base.transition_ev + sign * deltaEv, 0, MAX_TRANSITION) });
    }
  }

  function end(event) {
    if (!drag || (event?.pointerId != null && event.pointerId !== drag.pointerId)) return;
    const { pointerId } = drag;
    drag = null;
    if (event?.pointerId != null && plot?.hasPointerCapture?.(event.pointerId)) plot.releasePointerCapture(event.pointerId);
    manualEdit.endAdjustmentHistoryGesture('tonal_zones');
    endDevelopDrag(pointerId);
  }
  onDestroy(end);

  function plotDouble(event) {
    const point = fraction(event);
    const ev = evAt(point.x);
    const zone = zoneAt(ev);
    if (zone) patchZone(zone.id, { chroma: 0 });
    else addZone(Math.round(ev * 10) / 10, Math.round(clamp(amountAt(point.y), -1, 1) * 100) / 100);
  }

  function plotKey(event) {
    if (!selected) return;
    const step = event.shiftKey ? 1 : 0.1;
    if (event.key === 'ArrowLeft') patchZone(selected.id, { center_ev: clamp(selected.center_ev - step, EV_MIN, EV_MAX) });
    else if (event.key === 'ArrowRight') patchZone(selected.id, { center_ev: clamp(selected.center_ev + step, EV_MIN, EV_MAX) });
    else if (event.key === 'ArrowUp') patchZone(selected.id, { chroma: clamp(selected.chroma + step / 10, -1, 1) });
    else if (event.key === 'ArrowDown') patchZone(selected.id, { chroma: clamp(selected.chroma - step / 10, -1, 1) });
    else if (event.key === 'Delete' || event.key === 'Backspace') removeZone(selected.id);
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  function setNumber(field, lo, hi, event) {
    const value = Number(event.currentTarget.value);
    if (selected && Number.isFinite(value)) patchZone(selected.id, { [field]: clamp(value, lo, hi) });
  }

  const amountSpec = $derived({
    field: 'tonal_zones',
    labelKey: 'manualEdit.basic.tonalZones.amount',
    trackClass: 'me-saturation-gradient',
    min: -100,
    max: 100,
    step: 1,
    defaultValue: 0,
    value: Math.round((selected?.chroma ?? 0) * 100),
    commit: (value) => selected && patchZone(selected.id, { chroma: value / 100 }),
  });

  const edges = $derived(
    selected
      ? {
          plateauLeft: selected.center_ev - selected.half_width_ev,
          plateauRight: selected.center_ev + selected.half_width_ev,
          outerLeft: selected.center_ev - selected.half_width_ev - selected.transition_ev,
          outerRight: selected.center_ev + selected.half_width_ev + selected.transition_ev,
        }
      : null,
  );
</script>

<svelte:window onblur={end} />

<div class="tz">
  <div class="tz-head">
    <div class="tz-chips" role="listbox" aria-label={t('manualEdit.basic.tonalZones.title')}>
      {#each zones as zone (zone.id)}
        <button
          type="button"
          role="option"
          class="tz-chip"
          class:selected={selected?.id === zone.id}
          class:off={!zone.enabled}
          aria-selected={selected?.id === zone.id}
          aria-label={t('manualEdit.basic.tonalZones.select', { ev: formatEv(zone.center_ev) })}
          onclick={() => (selectedId = zone.id)}
        >
          <span class="tz-chip-amount" style:--amount={zone.chroma}></span>
          {formatEv(zone.center_ev)}
        </button>
      {/each}
    </div>
    <button
      type="button"
      class="tz-tool"
      disabled={zones.length >= MAX_ZONES}
      aria-label={t('manualEdit.basic.tonalZones.add')}
      onclick={() => addZone()}
    ><MenuIcon name="add" size={14} /></button>
  </div>

  <div
    class="tz-plot"
    class:is-dragging={Boolean(drag)}
    bind:this={plot}
    role="slider"
    tabindex="0"
    aria-label={t('manualEdit.basic.tonalZones.title')}
    aria-valuemin={-100}
    aria-valuemax={100}
    aria-valuenow={Math.round((selected?.chroma ?? 0) * 100)}
    onpointerdown={plotDown}
    onpointermove={move}
    onpointerup={end}
    onpointercancel={end}
    onlostpointercapture={end}
    ondblclick={plotDouble}
    onkeydown={plotKey}
  >
    <svg viewBox="0 0 {W} {H}" preserveAspectRatio="none" aria-hidden="true">
      {#if histogramPath}<path class="tz-histogram" d={histogramPath} />{/if}
      {#each AXIS_TICKS as ev (ev)}
        <line class="tz-grid" class:mid={ev === 0} x1={x(ev)} x2={x(ev)} y1="0" y2={H} />
      {/each}
      <line class="tz-zero" x1="0" x2={W} y1={H / 2} y2={H / 2} />
      {#if areaPath}
        <clipPath id="tz-above"><rect x="0" y="0" width={W} height={H / 2} /></clipPath>
        <clipPath id="tz-below"><rect x="0" y={H / 2} width={W} height={H / 2} /></clipPath>
        <path class="tz-area boost" d={areaPath} clip-path="url(#tz-above)" />
        <path class="tz-area cut" d={areaPath} clip-path="url(#tz-below)" />
        <path class="tz-curve" d={curvePath} />
      {/if}
      {#if footprintPath}<path class="tz-footprint" d={footprintPath} />{/if}
      {#if edges}
        {#each [edges.outerLeft, edges.outerRight] as ev, index (index)}
          <line class="tz-edge outer" x1={x(ev)} x2={x(ev)} y1={PAD} y2={H - PAD} />
        {/each}
        {#each [edges.plateauLeft, edges.plateauRight] as ev, index (index)}
          <line class="tz-edge" x1={x(ev)} x2={x(ev)} y1={PAD} y2={H - PAD} />
        {/each}
      {/if}
    </svg>
    {#each zones as zone (zone.id)}
      <span
        class="tz-dot"
        class:selected={selected?.id === zone.id}
        class:off={!zone.enabled}
        style:left="{(x(zone.center_ev) / W) * 100}%"
        style:top="{(y(zone.chroma) / H) * 100}%"
      ></span>
    {/each}
    {#if edges}
      {#each [['transition-left', edges.outerLeft], ['width-left', edges.plateauLeft], ['width-right', edges.plateauRight], ['transition-right', edges.outerRight]] as [mode, ev] (mode)}
        <button
          type="button"
          tabindex="-1"
          class="tz-handle"
          class:outer={mode.startsWith('transition')}
          style:left="{(clamp(x(ev), 0, W) / W) * 100}%"
          aria-label={t(mode.startsWith('transition') ? 'manualEdit.basic.tonalZones.transition' : 'manualEdit.basic.tonalZones.width')}
          onpointerdown={(event) => begin(event, mode, selected)}
        ></button>
      {/each}
    {/if}
  </div>
  <div class="tz-axis" aria-hidden="true">
    <span class="tz-ramp"></span>
    {#each AXIS_TICKS as ev, index (ev)}
      <span
        class="tz-tick"
        class:mid={ev === 0}
        class:first={index === 0}
        class:last={index === AXIS_TICKS.length - 1}
        style:left="{(x(ev) / W) * 100}%"
      >{tickLabel(ev)}</span>
    {/each}
  </div>

  {#if selected}
    <Slider spec={amountSpec} variant="develop" density="spacious" />
    <div class="tz-values">
      {#each [['center_ev', 'center', EV_MIN, EV_MAX, selected.center_ev], ['half_width_ev', 'width', MIN_HALF_WIDTH, MAX_HALF_WIDTH, selected.half_width_ev], ['transition_ev', 'transition', 0, MAX_TRANSITION, selected.transition_ev]] as [field, key, lo, hi, value] (field)}
        <label>
          <span>{t(`manualEdit.basic.tonalZones.${key}`)}</span>
          <input type="number" step="0.1" min={lo} max={hi} value={value.toFixed(1)} onchange={(event) => setNumber(field, lo, hi, event)} />
        </label>
      {/each}
      <div class="tz-actions">
        <button
          type="button"
          class="tz-tool"
          class:is-off={!selected.enabled}
          aria-pressed={!selected.enabled}
          aria-label={t('manualEdit.basic.tonalZones.enabled')}
          title={t('manualEdit.basic.tonalZones.enabled')}
          onclick={() => patchZone(selected.id, { enabled: !selected.enabled })}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <circle cx="8" cy="8" r="5.5" />
            {#if selected.enabled}<path d="M5.6 8.2 7.3 9.9l3.1-3.6" />{:else}<path d="M4.2 11.8 11.8 4.2" />{/if}
          </svg>
        </button>
        <button
          type="button"
          class="tz-tool"
          aria-label={t('manualEdit.basic.tonalZones.remove')}
          onclick={() => removeZone(selected.id)}
        ><MenuIcon name="remove" size={14} /></button>
      </div>
    </div>
  {/if}
</div>

<style>
  .tz {
    --tz-histogram: color-mix(in srgb, var(--text-muted) 16%, transparent);
    --tz-boost: color-mix(in srgb, var(--accent-orange) 26%, transparent);
    --tz-cut: color-mix(in srgb, var(--text-muted) 22%, transparent);
    display: grid;
    gap: var(--space-2xs);
    padding-block: var(--space-2xs);
  }
  .tz-head {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-lg);
  }
  .tz-chips {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .tz-chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--text-muted);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }
  .tz-chip.selected {
    color: var(--text-bright);
    border-color: var(--text-muted);
  }
  .tz-chip.off {
    opacity: 0.45;
    text-decoration: line-through;
  }
  .tz-chip-amount {
    width: var(--space-2xs);
    height: var(--space-sm);
    border-radius: var(--radius-sm);
    box-shadow: inset 0 0 0 1px var(--border-light);
    background:
      linear-gradient(
        to top,
        transparent calc(50% + min(var(--amount), 0) * -50%),
        var(--text-muted) calc(50% + min(var(--amount), 0) * -50%),
        var(--text-muted) calc(50% + max(var(--amount), 0) * 50%),
        transparent calc(50% + max(var(--amount), 0) * 50%)
      );
  }
  .tz-tool {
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
  }
  .tz-tool:hover:not(:disabled),
  .tz-tool:focus-visible {
    color: var(--text-bright);
    border-color: var(--border-light);
  }
  .tz-tool.is-off {
    color: var(--text-bright);
    border-color: var(--border-light);
  }
  .tz-tool:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .tz-tool svg {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .tz-plot {
    position: relative;
    height: calc(var(--space-xl) * 3.6);
    background: var(--bg-input);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    cursor: crosshair;
    touch-action: none;
    user-select: none;
  }
  .tz-plot:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .tz-plot svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
    pointer-events: none;
  }
  .tz-histogram {
    fill: var(--tz-histogram);
  }
  .tz-grid {
    stroke: var(--text);
    stroke-opacity: 0.07;
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .tz-grid.mid {
    stroke-opacity: 0.2;
  }
  .tz-zero {
    stroke: var(--text-muted);
    stroke-opacity: 0.5;
    stroke-width: 1;
    stroke-dasharray: 3 3;
    vector-effect: non-scaling-stroke;
  }
  .tz-area.boost {
    fill: var(--tz-boost);
  }
  .tz-area.cut {
    fill: var(--tz-cut);
  }
  .tz-curve {
    fill: none;
    stroke: var(--text-bright);
    stroke-width: 1.5;
    vector-effect: non-scaling-stroke;
  }
  .tz-footprint {
    fill: none;
    stroke: var(--text-bright);
    stroke-opacity: 0.55;
    stroke-width: 1;
    stroke-dasharray: 2 3;
    vector-effect: non-scaling-stroke;
  }
  .tz-edge {
    stroke: var(--text-muted);
    stroke-opacity: 0.6;
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .tz-edge.outer {
    stroke-dasharray: 1 3;
  }
  .tz-dot {
    position: absolute;
    box-sizing: border-box;
    width: 10px;
    height: 10px;
    border: 1.5px solid var(--text-muted);
    border-radius: 50%;
    background: var(--bg-input);
    transform: translate(-50%, -50%);
    pointer-events: none;
  }
  .tz-dot.selected {
    width: 13px;
    height: 13px;
    border: 2px solid var(--text-bright);
  }
  .tz-dot.off {
    opacity: 0.4;
  }
  .is-dragging .tz-dot.selected {
    width: 15px;
    height: 15px;
  }
  .tz-handle {
    position: absolute;
    top: 50%;
    width: 7px;
    height: var(--space-md);
    padding: 0;
    background: var(--bg-elevated);
    border: 1px solid var(--text-bright);
    border-radius: var(--radius-sm);
    transform: translate(-50%, -50%);
    cursor: ew-resize;
  }
  .tz-handle.outer {
    height: var(--space-sm);
    border-color: var(--text-muted);
  }
  .tz-axis {
    position: relative;
    height: calc(var(--fs-3xs) + var(--space-xs));
    color: var(--text-muted);
    font: var(--fs-3xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .tz-ramp {
    position: absolute;
    inset-inline: 0;
    top: 0;
    height: var(--radius);
    background: var(--tone-zone-track);
    border-radius: var(--radius-pill);
  }
  .tz-tick {
    position: absolute;
    bottom: 0;
    translate: -50% 0;
  }
  .tz-tick.first {
    translate: 0 0;
  }
  .tz-tick.last {
    translate: -100% 0;
  }
  .tz-tick.mid {
    color: var(--text);
  }
  .tz-values {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr)) auto;
    align-items: end;
    gap: var(--space-2xs);
  }
  .tz-values label {
    display: grid;
    gap: var(--space-3xs);
    color: var(--text-muted);
    font: var(--fs-3xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }
  .tz-values input {
    min-width: 0;
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--text);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font: 600 var(--fs-xs) / 1 var(--mono);
    text-align: center;
    font-variant-numeric: tabular-nums;
    appearance: textfield;
  }
  .tz-values input:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .tz-values input::-webkit-inner-spin-button,
  .tz-values input::-webkit-outer-spin-button {
    appearance: none;
    margin: 0;
  }
  .tz-actions {
    display: flex;
    gap: var(--space-3xs);
  }
</style>
