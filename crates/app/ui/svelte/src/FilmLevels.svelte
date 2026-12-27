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
  // The levels of a film scan on the negative's own densities: from the clear
  // film, which prints black, to the density that prints white, with scene
  // grey between them. Together or one channel at a time; the ramp under the
  // plot is the tone each density prints at.
  import { clampNumber as clamp } from '../../shared/utils.js';
  import TabStrip from './TabStrip.svelte';
  import ColorSwatch from './atoms/ColorSwatch.svelte';
  import { filmNegativeScope } from '../../features/manual-edit/api.js';
  import { showToast } from '../../shared/toast.js';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';
  import { LEAST_RANGE, invert } from './lib/film-negative.svelte.js';
  import { follower } from './lib/follower.js';
  import { manualEdit, photoEdit, selectReadable } from './lib/store-bridge.js';
  import { t } from './lib/i18n.js';

  let { compact = false } = $props();

  const FAMILY = 'film_negative';
  const W = 1000;
  const H = 100;
  const HEADROOM = 8;
  const FINE_SCALE = 0.3;
  // The solvable midtones, a little inside the render's own bounds.
  const GREY = { min: 0.2, max: 0.9 };
  const CHANNELS = ['red', 'green', 'blue'];
  const GREEN = 1;
  const tabs = $derived([
    { key: 'all', label: t('manualEdit.toneCurve.channelMaster') },
    ...CHANNELS.map((key) => ({
      key,
      label: t(`manualEdit.field.${key}`),
      swatch: `var(--slider-swatch-${key})`,
    })),
  ]);

  const settings = $derived(photoEdit.adjustments?.film_negative);
  const color = $derived(settings?.stock === 'Color');
  let tab = $state('all');
  const channel = $derived(color ? CHANNELS.indexOf(tab) : -1);
  const lead = $derived(channel < 0 ? GREEN : channel);

  // Read again when the photo, its stock or its lens change, up to half a
  // minute while the photo is still being prepared; the handles leave the plot
  // where it is.
  const scopeKey = selectReadable((state) => JSON.stringify([
    state?.photoPath, state?.adjustments?.film_negative?.stock, state?.adjustments?.lens_corrections,
  ]));
  let scope = $state.raw(null);
  let attempts = 0;
  let retry = null;
  const wantScope = follower(filmNegativeScope, (read, job, latest) => {
    if (!latest) return;
    if (read) scope = read;
    else if (--attempts > 0) retry = setTimeout(() => wantScope(job.key, manualEdit.getState()), 250);
  });
  $effect(() => {
    attempts = 120;
    wantScope($scopeKey, manualEdit.getState());
    return () => { clearTimeout(retry); wantScope(''); };
  });

  const span = $derived(scope ? scope.high - scope.low : 1);
  const x = (density) => clamp((density - scope.low) / span, 0, 1);
  const blackOf = (c, of = settings) => Math.log10(scope.origin[c] / of.base[c]);
  const whiteOf = (c, of = settings) => blackOf(c, of) + of.white[c];
  const levels = $derived.by(() => {
    if (!scope || !settings || !(settings.base[lead] > 0) || !(settings.white[lead] > 0)) return null;
    const black = blackOf(lead);
    const white = whiteOf(lead);
    return { black, white, grey: black + settings.grey * (white - black) };
  });
  // The colour of the clear film marks where it sits.
  const filmColor = $derived.by(() => {
    const peak = Math.max(...(settings?.base ?? [0]));
    if (!(peak > 0)) return 'transparent';
    return `color(rec2020 ${settings.base.map((v) => (Math.max(v, 0) / peak) ** (1 / 2.4)).join(' ')})`;
  });

  // Together the channels lie where they print, each stretched onto green's
  // levels: a balanced negative shows them over one another. Alone, a channel
  // lies on its own densities.
  const shapes = $derived.by(() => {
    if (!scope || !levels) return [];
    const shown = color ? CHANNELS.map((key, c) => ({ key, c })) : [{ key: 'grey', c: GREEN }];
    return shown.map(({ key, c }) => {
      const bins = scope.bins[c].map(Math.sqrt);
      const peak = Math.max(...bins, 1e-6);
      const [black, stretch] = channel < 0
        ? [blackOf(c), (levels.white - levels.black) / settings.white[c]]
        : [levels.black, 1];
      const points = bins.map((value, index) => {
        const density = scope.low + (index / (bins.length - 1)) * span;
        const printed = levels.black + (density - black) * stretch;
        return `${(((printed - scope.low) / span) * W).toFixed(1)} ${(H - (value / peak) * (H - HEADROOM)).toFixed(2)}`;
      });
      const line = `M${points.join('L')}`;
      const [first, last] = [points[0], points.at(-1)].map((point) => point.split(' ')[0]);
      return { key, c, line, area: `${line}L${last} ${H}L${first} ${H}Z` };
    });
  });

  let plot = $state(null);
  let drag = $state(null);

  // Where a handle can stand: on the scale, clear of the others.
  function limits(handle, of = settings) {
    const [black, white] = [blackOf(lead, of), whiteOf(lead, of)];
    if (handle === 'grey') return [GREY.min, GREY.max].map((share) => black + share * (white - black));
    return handle === 'black' ? [scope.low, white - LEAST_RANGE] : [black + LEAST_RANGE, scope.high];
  }

  // Handles write the settings they stand for; the others hold their place.
  function place(handle, density, from) {
    const travel = clamp(density, ...limits(handle, from)) - blackOf(lead, from);
    if (handle === 'grey') {
      manualEdit.setAdjustmentsPath(`${FAMILY}.grey`, travel / from.white[lead]);
      return;
    }
    const base = [...from.base];
    const white = [...from.white];
    for (const c of channel < 0 ? [0, 1, 2] : [channel]) {
      if (handle === 'black') {
        base[c] = from.base[c] / 10 ** travel;
        white[c] = Math.max(from.white[c] - travel, LEAST_RANGE);
      } else white[c] = (from.white[c] * travel) / from.white[lead];
    }
    manualEdit.setAdjustmentsPaths([[`${FAMILY}.base`, base], [`${FAMILY}.white`, white]], FAMILY);
  }

  const at = (event) => {
    const box = plot.getBoundingClientRect();
    return scope.low + ((event.clientX - box.left) / box.width) * span;
  };
  const nearest = (density) => ['black', 'grey', 'white']
    .reduce((best, key) => (Math.abs(levels[key] - density) < Math.abs(levels[best] - density) ? key : best), 'black');

  function begin(event) {
    if (!levels || drag || event.button !== 0) return;
    event.preventDefault();
    const start = at(event);
    const handle = event.target.closest('[data-handle]')?.dataset.handle ?? nearest(start);
    drag = { handle, pointerId: event.pointerId, start, density: levels[handle], from: settings };
    plot.setPointerCapture?.(event.pointerId);
    plot.querySelector(`[data-handle='${handle}'] input`).focus({ preventScroll: true });
    manualEdit.beginAdjustmentHistoryGesture(FAMILY);
    beginDevelopDrag(event.pointerId, FAMILY);
  }
  function move(event) {
    if (drag?.pointerId !== event.pointerId) return;
    const travel = (at(event) - drag.start) * (event.shiftKey ? FINE_SCALE : 1);
    place(drag.handle, drag.density + travel, drag.from);
  }
  function end(event) {
    if (!drag || (event?.pointerId != null && event.pointerId !== drag.pointerId)) return;
    const { pointerId } = drag;
    drag = null;
    manualEdit.endAdjustmentHistoryGesture(FAMILY);
    endDevelopDrag(pointerId);
  }
  // Another photo ends the drag and empties the plot.
  $effect(() => {
    void photoEdit.photoPath;
    return () => {
      end();
      scope = null;
    };
  });
</script>

<svelte:window onblur={end} />

{#snippet channelTab(item)}
  {#if item.swatch}<ColorSwatch color={item.swatch} />{:else}RGB{/if}
{/snippet}

<div class="film-levels" class:compact class:is-dragging={Boolean(drag)} style:--film-color={filmColor}>
  {#if color && !compact}
    <TabStrip {tabs} active={tab} onselect={(next) => (tab = next)} renderTab={channelTab} />
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="film-levels-stage"
    bind:this={plot}
    dir="ltr"
    style:--black={levels ? `${x(levels.black) * 100}%` : '0%'}
    style:--grey={levels ? `${x(levels.grey) * 100}%` : '50%'}
    style:--white={levels ? `${x(levels.white) * 100}%` : '100%'}
    onpointerdown={begin}
    onpointermove={move}
    onpointerup={end}
    onpointercancel={end}
    onlostpointercapture={end}
    ondblclick={() => invert(settings.stock).catch((error) => showToast(String(error), 'error'))}
  >
    <div class="film-levels-plot">
      <svg viewBox="0 0 {W} {H}" preserveAspectRatio="none" aria-hidden="true">
        {#each [1, 2, 3] as index (index)}
          <line class="grid" x1={(index / 4) * W} x2={(index / 4) * W} y1="0" y2={H} />
        {/each}
        {#each shapes as shape (shape.key)}
          <g class="shape {shape.key}" class:aside={channel >= 0 && shape.c !== channel}>
            <path class="area" d={shape.area} />
            <path class="line" d={shape.line} />
          </g>
        {/each}
      </svg>
      <span class="outside black" aria-hidden="true"></span>
      <span class="outside white" aria-hidden="true"></span>
    </div>
    <span class="film-levels-ramp" aria-hidden="true"></span>
    {#if levels}
      {#each ['black', 'grey', 'white'] as handle (handle)}
        {@const [min, max] = limits(handle)}
        <span class="handle {handle}" data-handle={handle}>
          <input
            type="range"
            aria-label={t(`manualEdit.filmNegative.${handle}`)}
            {min}
            {max}
            step="0.01"
            value={levels[handle]}
            oninput={(event) => place(handle, Number(event.currentTarget.value), settings)}
          />
        </span>
      {/each}
    {/if}
  </div>
</div>

<style>
  .film-levels {
    display: grid;
    gap: var(--space-2xs);
  }
  .film-levels-stage {
    position: relative;
    padding-bottom: var(--space-lg);
    cursor: ew-resize;
    touch-action: none;
    user-select: none;
  }
  .film-levels-plot {
    position: relative;
    height: calc(var(--space-xl) * 3.4);
    overflow: hidden;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .compact .film-levels-plot {
    height: calc(var(--space-xl) * 1.1);
  }
  .film-levels-plot svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  .grid {
    stroke: var(--surface-glint-strong);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .shape {
    --shape: var(--text-muted);
    mix-blend-mode: screen;
    transition: opacity var(--dur-fast) var(--ease-hover);
  }
  :global(:root[data-scheme='light']) .shape { mix-blend-mode: multiply; }
  .shape.red { --shape: var(--slider-swatch-red); }
  .shape.green { --shape: var(--slider-swatch-green); }
  .shape.blue { --shape: var(--slider-swatch-blue); }
  .shape.aside { opacity: 0.22; }
  .shape .area {
    fill: var(--shape);
    opacity: 0.42;
  }
  .shape .line {
    fill: none;
    stroke: var(--shape);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  /* What the print loses on either side. */
  .outside {
    position: absolute;
    inset-block: 0;
    background: color-mix(in srgb, var(--bg-input) 72%, transparent);
  }
  .outside.black { left: 0; width: var(--black); }
  .outside.white { left: var(--white); right: 0; }
  .film-levels-ramp {
    position: absolute;
    inset-inline: 0;
    bottom: var(--space-sm);
    height: var(--space-3xs);
    background: linear-gradient(
      90deg,
      var(--hsl-luminance-shadow) var(--black),
      var(--slider-swatch-neutral) var(--grey),
      var(--hsl-luminance-highlight) var(--white)
    );
    border-radius: var(--radius-pill);
    box-shadow: 0 0 0 1px var(--border);
  }
  /* A line down the plot and the slider's own thumb on the ramp. */
  .handle {
    position: absolute;
    top: 0;
    bottom: 0;
    width: calc(var(--slider-thumb-width) + var(--space-2xs));
    transform: translateX(-50%);
  }
  .handle::before {
    position: absolute;
    inset-block: 1px calc(var(--space-sm) + var(--space-3xs));
    left: 50%;
    width: 1px;
    background: var(--text-muted);
    content: '';
  }
  .handle::after {
    position: absolute;
    bottom: calc(var(--space-sm) - (var(--slider-thumb-height) - var(--space-3xs)) / 2);
    left: 50%;
    box-sizing: border-box;
    width: var(--slider-thumb-width);
    height: var(--slider-thumb-height);
    background: var(--bg-elevated);
    border: 1px solid var(--text-muted);
    border-radius: var(--radius-sm);
    transform: translateX(-50%);
    transition: border-color var(--dur-fast) var(--ease-hover);
    content: '';
  }
  .handle.black { left: var(--black); }
  .handle.black::before { background: var(--film-color); }
  .handle.black::after { background: var(--hsl-luminance-shadow); }
  .handle.grey { left: var(--grey); }
  .handle.grey::before { background: transparent; }
  .handle.grey::after { background: var(--slider-swatch-neutral); }
  .handle.white { left: var(--white); }
  .handle.white::after { background: var(--hsl-luminance-highlight); }
  /* The keys of a slider, under the handle's own look. */
  .handle input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    pointer-events: none;
  }
  .handle:hover::after,
  .handle:has(:focus-visible)::after,
  .is-dragging .handle:hover::after {
    border-color: var(--primary);
  }
</style>
