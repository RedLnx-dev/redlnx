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
  let { label, ratio = null, active = false, onclick } = $props();

  const BOX = 24;
  const known = $derived(ratio > 0);
  const scale = $derived.by(() => {
    const r = known ? ratio : 1;
    return { x: r >= 1 ? 1 : r, y: r >= 1 ? 1 / r : 1 };
  });
</script>

<button type="button" class="aspect-chip" class:is-active={active} aria-pressed={active} {onclick}>
  <svg viewBox="0 0 {BOX} {BOX}" aria-hidden="true">
    <rect
      x="0"
      y="0"
      width={BOX}
      height={BOX}
      vector-effect="non-scaling-stroke"
      class:is-free={!known}
      style="transform: scale({scale.x}, {scale.y})"
    />
  </svg>
  <span>{label}</span>
</button>

<style>
  .aspect-chip {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-2xs) var(--space-3xs);
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--sans);
    text-transform: none;
    background: transparent;
    border: 0;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background var(--dur-fast) var(--ease-hover);
  }
  .aspect-chip svg {
    width: var(--space-xl);
    height: var(--space-xl);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
  }
  .aspect-chip rect {
    transform-box: fill-box;
    transform-origin: center;
    transition: transform var(--dur-base) var(--ease-out);
  }
  .aspect-chip rect.is-free {
    stroke-dasharray: 3 2;
  }
  .aspect-chip:hover,
  .aspect-chip:focus-visible {
    color: var(--text-bright);
    background: var(--bg-subtle);
  }
  .aspect-chip:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .aspect-chip.is-active {
    color: var(--primary);
    background: var(--primary-bg);
  }
</style>
