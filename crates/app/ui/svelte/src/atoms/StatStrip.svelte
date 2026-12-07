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
  // A horizontal strip of labelled stats from `stats` ({ value, label });
  // layout only. Looks via `variant`:
  //   • grid     — equal-width bordered cells, value over caption (a)
  //   • sentence — inline value+caption pairs on a top/bottom rule (b)
  //   • table    — two-column rows (caption | value) in a bordered box (c)
  let { stats = [], variant = 'grid' } = $props();
</script>

{#if variant === 'sentence'}
  <p class="strip sentence">
    {#each stats as s, i (s.label)}
      {#if i > 0}<i></i>{/if}
      <strong>{s.value}</strong>
      <span>{s.label}</span>
    {/each}
  </p>
{:else if variant === 'table'}
  <dl class="strip table">
    {#each stats as s (s.label)}
      <div>
        <dt>{s.label}</dt>
        <dd>{s.value}</dd>
      </div>
    {/each}
  </dl>
{:else}
  <section class="strip grid">
    {#each stats as s (s.label)}
      <div>
        <strong>{s.value}</strong>
        <span>{s.label}</span>
      </div>
    {/each}
  </section>
{/if}

<style>
  .strip {
    width: 100%;
    margin: 0;
    font-family: var(--mono);
  }

  /* a, grid */
  .strip.grid {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    border: 1px solid var(--border);
  }
  .strip.grid div {
    display: grid;
    gap: var(--space-2xs);
    padding: 0.85rem 1rem;
    background: var(--bg-elevated);
    border-right: 1px solid var(--border);
  }
  .strip.grid div:last-child {
    border-right: 0;
  }
  .strip.grid strong {
    color: var(--text-bright);
    font-size: var(--fs-md);
    font-variant-numeric: tabular-nums;
  }
  .strip.grid span {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    font-weight: 700;
    text-transform: uppercase;
  }

  /* b, sentence */
  .strip.sentence {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.45rem;
    padding: 0.8rem 0;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
  }
  .strip.sentence strong {
    color: var(--text-bright);
    font-size: var(--fs-lg);
  }
  .strip.sentence span {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-transform: uppercase;
  }
  .strip.sentence i {
    width: 1.5rem;
    height: 1px;
    background: var(--border-light);
  }

  /* c, table */
  .strip.table {
    border: 1px solid var(--border-strong);
  }
  .strip.table div {
    display: grid;
    grid-template-columns: 1fr 1fr;
    padding: 0.65rem 0.8rem;
    border-bottom: 1px solid var(--border);
  }
  .strip.table div:last-child {
    border-bottom: 0;
  }
  .strip.table dt {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-transform: uppercase;
  }
  .strip.table dd {
    margin: 0;
    color: var(--text-bright);
    font-size: var(--fs-sm);
    font-weight: 700;
    text-align: right;
  }
</style>
