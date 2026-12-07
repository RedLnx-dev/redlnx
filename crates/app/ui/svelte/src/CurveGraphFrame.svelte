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
  import { onScopes } from '../../features/manual-edit/scopes.js';

  let { label, strip = false, histogramChannel = 'luma', content } = $props();

  const VIEW = 256;
  const STRIP = 14;
  // Keep vertical headroom so peaks read as tonal hills inside the near-square
  // curve box instead of stretching into vertical spikes against the top border.
  const HIST_HEIGHT = VIEW * 0.72;
  const SMOOTH_PASSES = 3;

  let svgEl = $state(null);
  let histFill = $state('');
  let histLine = $state('');
  const histColor = $derived(
    histogramChannel === 'red'
      ? 'var(--slider-swatch-red)'
      : histogramChannel === 'green'
        ? 'var(--slider-swatch-green)'
        : histogramChannel === 'blue'
          ? 'var(--slider-swatch-blue)'
          : 'var(--text-muted)',
  );

  function smoothHistogram(counts) {
    let cur = Float32Array.from(counts);
    let next = new Float32Array(cur.length);
    for (let pass = 0; pass < SMOOTH_PASSES; pass += 1) {
      for (let i = 0; i < cur.length; i += 1) {
        next[i] = ((cur[i - 1] ?? cur[i]) + 2 * cur[i] + (cur[i + 1] ?? cur[i])) / 4;
      }
      [cur, next] = [next, cur];
    }
    // Guard against a single clipped edge bin flattening the entire tonal range.
    const sorted = Float32Array.from(cur).sort();
    const p99 = sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.99))] || 0;
    const max = sorted[sorted.length - 1] || 0;
    const peak = Math.max(p99, max * 0.55);
    if (peak > 0) {
      for (let i = 0; i < cur.length; i += 1) cur[i] = Math.min(1, cur[i] / peak);
    }
    return cur;
  }

  $effect(() => {
    const channel = { red: 'r', green: 'g', blue: 'b' }[histogramChannel] ?? histogramChannel;
    const off = onScopes((scopes) => {
      const values = scopes?.histogram?.[channel];
      if (!values?.length) {
        histFill = '';
        histLine = '';
        return;
      }
      const norm = smoothHistogram(values);
      const last = Math.max(1, norm.length - 1);
      let line = '';
      for (let index = 0; index < norm.length; index += 1) {
        const x = ((index / last) * VIEW).toFixed(2);
        const y = (VIEW - norm[index] * HIST_HEIGHT).toFixed(2);
        line += `${index === 0 ? 'M' : ' L'} ${x} ${y}`;
      }
      histLine = line;
      histFill = `M 0 ${VIEW} ${line.slice(1)} L ${VIEW} ${VIEW} Z`;
    });
    return off;
  });
</script>

<svg
  bind:this={svgEl}
  class="curve-frame"
  class:has-strip={strip}
  viewBox="0 0 {VIEW} {strip ? VIEW + STRIP : VIEW}"
  preserveAspectRatio="none"
  role="group"
  aria-label={label}
>
  <g class="curve-frame-grid">
    {#each [1, 2, 3] as index (index)}
      <line x1={(index / 4) * VIEW} x2={(index / 4) * VIEW} y1="0" y2={VIEW} />
      <line x1="0" x2={VIEW} y1={(index / 4) * VIEW} y2={(index / 4) * VIEW} />
    {/each}
  </g>
  {#if histFill}
    <path class="curve-frame-hist" d={histFill} style:fill={histColor} />
    <path class="curve-frame-hist-edge" d={histLine} style:stroke={histColor} />
  {/if}
  <line class="curve-frame-identity" x1="0" y1={VIEW} x2={VIEW} y2="0" />
  {#if svgEl}
    {@render content?.(svgEl)}
  {/if}
</svg>

<style>
  .curve-frame {
    display: block;
    width: 100%;
    aspect-ratio: 1.15;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    touch-action: none;
  }
  .curve-frame.has-strip {
    aspect-ratio: 294.4 / 270;
  }
  .curve-frame-grid line {
    stroke: var(--surface-glint-strong);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .curve-frame-hist {
    opacity: 0.24;
    stroke: none;
  }
  .curve-frame-hist-edge {
    fill: none;
    opacity: 0.36;
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .curve-frame-identity {
    stroke: var(--border-light);
    stroke-width: 1;
    stroke-dasharray: 3 3;
  }
</style>
