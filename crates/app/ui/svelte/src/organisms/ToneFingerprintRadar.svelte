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
  // N-axis tone fingerprint. `axes`: `[{ label, value (0..1) }]`; the SVG
  // geometry comes from radarGeometry(). `variant`:
  //   • web    — filled polygon over a concentric grid + neutral ring (a)
  //   • spokes — directional spokes scaled per axis over a single circle (b)
  //   • matrix — labelled level bars with signed read-outs, no SVG (c)
  import { radarGeometry } from './radar-geometry.js';

  let { axes = [], variant = 'web', caption = 'Tone fingerprint', title = 'Profile 01' } = $props();

  const geo = $derived(radarGeometry(axes));
  const vb = $derived(`0 0 ${geo.size} ${geo.size}`);
</script>

{#if variant === 'matrix'}
  <section class="radar matrix">
    <header><span>{caption}</span><strong>{title}</strong></header>
    <div>
      {#each axes as a (a.label)}
        <b>{a.label}</b>
        <i class:negative={a.value < 0.5} style:--level="{Math.round(a.value * 100)}%"></i>
        <em>{a.display ?? Math.round((a.value - 0.5) * 100)}</em>
      {/each}
    </div>
  </section>
{:else}
  <figure class="radar {variant}">
    <figcaption>{caption}</figcaption>
    <svg viewBox={vb} role="img" aria-label="{axes.length} axis tone fingerprint radar">
      {#if variant === 'spokes'}
        <circle class="hoop" cx={geo.center} cy={geo.center} r={geo.center * 0.63} />
        <g class="axes">
          {#each geo.spokes as [x, y] (x + ',' + y)}
            <line x1={geo.center} y1={geo.center} x2={x} y2={y} />
          {/each}
        </g>
        <g class="values">
          {#each geo.dots as [x, y] (x + ',' + y)}
            <line x1={geo.center} y1={geo.center} x2={x} y2={y} />
          {/each}
        </g>
      {:else}
        <g class="grid">
          {#each geo.grid as ring (ring)}<polygon points={ring} />{/each}
          {#each geo.spokes as [x, y] (x + ',' + y)}
            <line x1={geo.center} y1={geo.center} x2={x} y2={y} />
          {/each}
        </g>
        <polygon class="neutral" points={geo.neutral} />
        <polygon class="data" points={geo.polygon} />
        <g class="dots">
          {#each geo.dots as [x, y] (x + ',' + y)}<circle cx={x} cy={y} r="3" />{/each}
        </g>
      {/if}
      <g class="labels">
        {#each geo.labels as l (l.text)}<text x={l.x} y={l.y}>{l.text}</text>{/each}
      </g>
    </svg>
  </figure>
{/if}

<style>
  .radar {
    width: min(520px, 100%);
    margin: 0;
    padding: 1.1rem;
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    font-family: var(--mono);
  }
  figcaption {
    margin-bottom: 0.8rem;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: 700;
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  svg {
    display: block;
    width: 100%;
    overflow: visible;
  }
  .grid polygon,
  .grid line,
  .hoop,
  .axes line {
    fill: none;
    stroke: var(--border);
    stroke-width: 1;
  }
  .neutral {
    fill: none;
    stroke: var(--text-muted);
    stroke-width: 1;
    stroke-dasharray: 3 3;
  }
  .data {
    fill: var(--primary-bg);
    stroke: var(--primary);
    stroke-width: 2;
  }
  .dots circle {
    fill: var(--primary);
  }
  .values line {
    stroke: var(--primary);
    stroke-width: 5;
    stroke-linecap: square;
  }
  .labels text {
    fill: var(--text-muted);
    font: 700 7px var(--mono);
    text-anchor: middle;
    dominant-baseline: middle;
  }

  /* c, matrix — labelled level bars with signed read-outs */
  .matrix {
    padding: 0;
    border-color: var(--border-strong);
  }
  .matrix header {
    display: flex;
    justify-content: space-between;
    padding: var(--space-sm);
    border-bottom: 1px solid var(--border);
  }
  .matrix header span {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-transform: uppercase;
  }
  .matrix header strong {
    color: var(--primary);
    font-size: var(--fs-xs);
  }
  .matrix > div {
    display: grid;
    grid-template-columns: 4rem 1fr 3rem;
    align-items: center;
    gap: var(--space-xs);
    padding: 0.8rem;
    background: var(--bg-subtle);
  }
  .matrix b,
  .matrix em {
    font-size: var(--fs-2xs);
  }
  .matrix b {
    color: var(--text-muted);
  }
  .matrix em {
    color: var(--text-bright);
    font-style: normal;
    text-align: right;
  }
  .matrix i {
    height: 0.45rem;
    background: linear-gradient(90deg, var(--primary) 0 var(--level), var(--bg-input) var(--level));
  }
  .matrix i.negative {
    background: linear-gradient(90deg, var(--error) 0 var(--level), var(--bg-input) var(--level));
  }
</style>
