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
  // Shooting-conditions match. `rows`: `[{ label, segments }]`, each segment
  // `{ label, pct, tone? }` (tone 'strong' = primary fill, else muted); the host
  // computes the distribution. `title` + `summary` caption the panel; `chips`
  // is the header tag list (variant a). `variant`:
  //   • a — stacked percentage bars per row, brutalist panel.
  //   • b — single-marker rulers (the dominant segment positions the marker).
  //   • c — compact table: label, bar, readout.
  import { t } from '../lib/i18n.js';

  let { variant = 'a', title = t('styles.statsShooting'), rows = [], chips = [], summary } = $props();

  // The marker/bar variants (b, c) collapse each row to its dominant segment.
  const lead = (segments) =>
    segments.reduce((a, b) => (b.pct > a.pct ? b : a), segments[0] ?? { label: '', pct: 0 });
</script>

{#if variant === 'b'}
  <section class="match b">
    <header>{title}</header>
    {#each rows as row (row.label)}
      {@const s = lead(row.segments)}
      <div>
        <span>{s.label.split(' ')[0]}</span>
        <i style="--x:{s.pct}%"></i>
        <b>{s.pct}%</b>
      </div>
    {/each}
    {#if summary}<footer>{t('styles.statsMedian')}: {summary}</footer>{/if}
  </section>
{:else if variant === 'c'}
  <table class="match c">
    <caption>{title}</caption>
    <tbody>
      {#each rows as row (row.label)}
        {@const s = lead(row.segments)}
        <tr>
          <th>{row.label}</th>
          <td><i style="--w:{s.pct}%"></i></td>
          <td>{s.label}</td>
        </tr>
      {/each}
      {#if summary}
        <tr><th>{t('styles.statsMedianCapture')}</th><td colspan="2">{summary}</td></tr>
      {/if}
    </tbody>
  </table>
{:else}
  <section class="match a">
    <header>
      <span>{title}</span>
      <div class="chips">
        {#each chips as chip}<b>{chip}</b>{/each}
      </div>
    </header>
    {#each rows as row (row.label)}
      <label>{row.label}</label>
      <div class="stack">
        {#each row.segments as s}
          <i class:strong={s.tone === 'strong'} style="width:{s.pct}%">{s.label}</i>
        {/each}
      </div>
    {/each}
    {#if summary}
      <footer><span>{t('styles.statsMedianCapture')}</span><strong>{summary}</strong></footer>
    {/if}
  </section>
{/if}

<style>
  .match {
    width: 100%;
    font-family: var(--mono);
  }

  /* ── a, stacked bars ──────────────────────────────────────────────────── */
  .a {
    padding: 1.2rem;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    box-shadow: var(--brut-shadow);
  }
  .a header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: var(--space-lg);
  }
  .a header > span,
  .a label,
  .a footer span {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: 700;
    text-transform: uppercase;
  }
  .chips {
    display: flex;
    gap: var(--space-xs);
  }
  .chips b {
    padding: 0.25rem 0.45rem;
    color: var(--text-bright);
    background: var(--bg-input);
    border: 1px solid var(--border);
    font-size: var(--fs-xs);
  }
  .a label {
    display: block;
    margin: 0.9rem 0 0.45rem;
  }
  .stack {
    display: flex;
    height: 1.9rem;
    overflow: hidden;
    background: var(--bg-input);
    border: 1px solid var(--border);
  }
  .stack i {
    display: grid;
    place-items: center;
    color: var(--text-bright);
    background: var(--text-muted);
    font-size: var(--fs-2xs);
    font-style: normal;
    font-weight: 700;
  }
  .stack i.strong {
    background: color-mix(in srgb, var(--primary) 58%, var(--bg-input));
  }
  .a footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: var(--space-md);
    padding-top: var(--space-md);
    border-top: 1px solid var(--border);
  }
  .a footer strong {
    color: var(--text-bright);
    font-size: var(--fs-sm);
  }

  /* ── b, rulers ────────────────────────────────────────────────────────── */
  .b {
    padding: var(--space-md);
    border-top: 1px solid var(--border-strong);
    border-bottom: 1px solid var(--border-strong);
  }
  .b header {
    margin-bottom: var(--space-md);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    font-weight: 700;
    text-transform: uppercase;
  }
  .b > div {
    display: grid;
    grid-template-columns: 6rem 1fr 3rem;
    align-items: center;
    gap: var(--space-md);
    margin: 0.8rem 0;
  }
  .b span,
  .b b {
    font-size: var(--fs-xs);
  }
  .b span {
    color: var(--text-muted);
  }
  .b b {
    color: var(--text-bright);
    text-align: right;
  }
  .b i {
    position: relative;
    height: 1px;
    background: var(--border-light);
  }
  .b i::after {
    content: '';
    position: absolute;
    left: var(--x);
    top: -4px;
    width: 9px;
    height: 9px;
    background: var(--primary);
    transform: translateX(-50%);
  }
  .b footer {
    padding-top: 0.8rem;
    color: var(--text-bright);
    border-top: 1px solid var(--border);
    font-size: var(--fs-xs);
    text-align: right;
  }

  /* ── c, table ─────────────────────────────────────────────────────────── */
  .c {
    border-collapse: collapse;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
  }
  .c caption {
    padding: var(--space-sm);
    color: var(--text-muted);
    border: 1px solid var(--border-strong);
    border-bottom: 0;
    font-size: var(--fs-xs);
    font-weight: 700;
    text-align: left;
    text-transform: uppercase;
  }
  .c th,
  .c td {
    padding: var(--space-sm);
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-xs);
  }
  .c tr:last-child th,
  .c tr:last-child td {
    border-bottom: 0;
  }
  .c th {
    color: var(--text-muted);
    font-weight: 400;
    text-align: left;
  }
  .c td {
    color: var(--text-bright);
  }
  .c td:nth-child(2) {
    width: 50%;
  }
  .c td i {
    display: block;
    width: var(--w);
    height: 0.45rem;
    background: var(--primary);
  }
  .c td:last-child {
    text-align: right;
  }
</style>
