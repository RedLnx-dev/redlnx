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
  // Read-only bipolar stat bar: the value sits on a [min, max] axis pivoting at
  // `origin` (default 0), drawn left (negative) or right (positive) of centre
  // with Slider's fill math. Looks via `variant`:
  //   • bar      — filled deflection bar with centre tick + 20% grid (a)
  //   • ruler    — baseline ruler with a square marker at the value (b)
  //   • lollipop — stick from centre with a square head at the value (c)
  let {
    label,
    value,
    min = -100,
    max = 100,
    origin = 0,
    format = (v) => (v > 0 ? `+${v}` : `${v}`),
    variant = 'bar',
    dense = false,
  } = $props();

  const positive = $derived(value >= origin);
  // span = half-axis on the active side; magnitude = fraction of full axis (so the
  // half-track maps to its own side's span, mirroring the kit's --magnitude).
  const span = $derived(positive ? max - origin : origin - min);
  const magnitude = $derived(`${(Math.abs(value - origin) / (span * 2)) * 100}%`);
  // ruler/lollipop want an absolute axis position for the marker.
  const offset = $derived(`${((value - min) / (max - min)) * 100}%`);
</script>

<div class="sb {variant}" class:positive class:negative={!positive} class:dense style:--magnitude={magnitude} style:--x={offset}>
  <span>{label}</span>
  {#if variant === 'lollipop'}
    <i style:--length={magnitude}><b></b></i>
  {:else}
    <div><i></i></div>
  {/if}
  <output>{format(value)}</output>
</div>

<style>
  .sb {
    display: grid;
    grid-template-columns: 7rem 1fr 3rem;
    align-items: center;
    gap: var(--space-md);
    font-family: var(--mono);
  }
  .sb > span {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-transform: uppercase;
  }
  .sb > output {
    color: var(--text-bright);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  /* dense, same bar inside a sidebar-width column, not a page column */
  .sb.dense {
    grid-template-columns: 4rem 1fr 2.4rem;
    gap: var(--space-2xs);
  }
  .sb.dense > span,
  .sb.dense > output {
    font-size: var(--fs-2xs);
  }
  .sb.dense.bar > div {
    height: var(--space-xs);
  }

  /* a, filled deflection bar */
  .sb.bar > div {
    position: relative;
    height: 0.8rem;
    background: var(--bg-input);
    border: 1px solid var(--border);
    overflow: visible;
  }
  .sb.bar > div::before {
    content: "";
    position: absolute;
    inset: 0;
    opacity: 0.65;
    background: repeating-linear-gradient(
      90deg,
      transparent 0,
      transparent calc(20% - 1px),
      var(--border-light) calc(20% - 1px),
      var(--border-light) 20%
    );
  }
  .sb.bar > div::after {
    content: "";
    position: absolute;
    left: 50%;
    top: -3px;
    width: 1px;
    height: 14px;
    background: var(--border-light);
  }
  .sb.bar i {
    position: absolute;
    z-index: 1;
    top: 2px;
    height: calc(100% - 4px);
    width: var(--magnitude);
    background: var(--primary);
  }
  .sb.bar.negative i {
    right: 50%;
  }
  .sb.bar.positive i {
    left: 50%;
  }

  /* b, baseline ruler */
  .sb.ruler > div {
    position: relative;
    height: 0.8rem;
    border-bottom: 1px solid var(--border-light);
  }
  .sb.ruler i {
    position: absolute;
    left: var(--x);
    bottom: -3px;
    width: 7px;
    height: 7px;
    background: var(--primary);
    transform: translateX(-50%);
  }

  /* c, lollipop */
  .sb.lollipop > i {
    position: relative;
    width: var(--length);
    height: 2px;
    background: var(--primary);
  }
  .sb.lollipop.positive > i {
    margin-left: 50%;
  }
  .sb.lollipop.negative > i {
    margin-left: calc(50% - var(--length));
  }
  .sb.lollipop b {
    position: absolute;
    right: -4px;
    top: -3px;
    width: 8px;
    height: 8px;
    background: var(--primary);
    border: 1px solid var(--border-strong);
  }
</style>
