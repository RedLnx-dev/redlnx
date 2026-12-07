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
  // Presentation only; tokens only. Two opposite corner brackets frame the
  // label and snap inward on hover; `selected` closes the frame. Corners are a
  // child span so hosts keep ::before/::after; `--kit-corners: none` hides
  // them.
  let {
    variant = 'secondary',
    size = 'md',
    type = 'button',
    disabled = false,
    block = false,
    selected = false,
    onclick,
    children,
    ...rest
  } = $props();
</script>

<button class="kit-btn {variant} {size}" class:block class:selected {type} {disabled} {onclick} {...rest}>
  <span class="kit-corners" aria-hidden="true"></span>
  {@render children?.()}
</button>

<style>
  .kit-btn {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-xs);
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--text);
    isolation: isolate;
    font: 700 var(--fs-xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
    white-space: nowrap;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover),
      transform var(--dur-press) var(--ease-out);
  }
  .kit-btn:not(:disabled):active {
    transform: translateY(1px);
  }
  .kit-btn:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .kit-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .kit-btn.block {
    width: 100%;
  }

  /* ── corners ──────────────────────────────────────────────────────────── */
  /* The frame carries the button's fill under the label, so pointing at the
     button pulls corners and fill in together. */
  .kit-corners {
    --corner: var(--space-2xs);
    display: var(--kit-corners, block);
    position: absolute;
    inset: 0;
    z-index: -1;
    background: var(--kit-fill, transparent);
    color: currentColor;
    pointer-events: none;
    transition:
      inset var(--dur-base) var(--ease-out),
      background-color var(--dur-fast) var(--ease-hover);
  }
  .kit-corners::before,
  .kit-corners::after {
    content: "";
    position: absolute;
    width: var(--corner);
    height: var(--corner);
    border: 0 solid currentColor;
    transition:
      width var(--dur-base) var(--ease-out),
      height var(--dur-base) var(--ease-out),
      inset var(--dur-base) var(--ease-out),
      border-color var(--dur-fast) var(--ease-hover);
  }
  .kit-corners::before {
    top: 0;
    left: 0;
    border-top-width: 1.5px;
    border-left-width: 1.5px;
  }
  .kit-corners::after {
    right: 0;
    bottom: 0;
    border-right-width: 1.5px;
    border-bottom-width: 1.5px;
  }
  .kit-btn:not(:disabled, .selected):hover .kit-corners {
    inset: var(--space-3xs);
  }
  /* ── size ─────────────────────────────────────────────────────────────── */
  .kit-btn.sm {
    padding: var(--btn-sm-pad-block) 0.85rem;
  }
  .kit-btn.md {
    padding: 0.65rem 1.2rem;
  }
  .kit-btn.lg {
    padding: 0.85rem 1.5rem;
    font-size: var(--fs-sm);
  }
  .kit-btn.xl {
    min-height: calc(var(--space-xl) * 2);
    padding: var(--space-md) var(--space-xl);
    font-size: var(--fs-md);
  }

  /* ── variant ──────────────────────────────────────────────────────────── */
  /* A framed button sits on a faint see-through veil, the same for every
     colour, so it reads as a button at rest; the bare-text variants stay bare.
     The veil lives in the frame: a host that hides the corners drops it too. */
  .kit-btn:where(.primary, .secondary, .danger) {
    --kit-fill: var(--btn-fill);
  }
  /* Pointed at, the veil thins as the frame pulls in. */
  .kit-btn.secondary:not(:disabled, .selected):hover {
    --kit-fill: var(--btn-fill-hover);
  }
  .kit-btn.primary {
    color: var(--primary);
  }
  .kit-btn.primary:not(:disabled):hover {
    --kit-fill: var(--primary-bg);
  }
  .kit-btn.secondary:not(:disabled):hover {
    color: var(--text-bright);
  }
  /* ghost and danger-quiet are bare text at rest; their corners appear when pointed at. */
  .kit-btn.ghost {
    color: var(--text-muted);
  }
  .kit-btn:is(.ghost, .danger-quiet) .kit-corners::before,
  .kit-btn:is(.ghost, .danger-quiet) .kit-corners::after {
    border-color: transparent;
  }
  .kit-btn.ghost:not(:disabled, .selected):hover {
    color: var(--text-bright);
  }
  .kit-btn.ghost:not(:disabled, .selected):hover .kit-corners::before,
  .kit-btn.ghost:not(:disabled, .selected):hover .kit-corners::after {
    border-color: var(--text-muted);
  }
  .kit-btn.danger {
    color: var(--error);
  }
  .kit-btn.danger:not(:disabled):hover {
    --kit-fill: var(--error-bg);
  }
  .kit-btn.danger-quiet {
    color: var(--error);
  }
  .kit-btn.danger-quiet:not(:disabled):hover .kit-corners::before,
  .kit-btn.danger-quiet:not(:disabled):hover .kit-corners::after {
    border-color: currentColor;
  }
  .kit-btn.selected,
  .kit-btn.selected:not(:disabled):hover {
    --kit-fill: var(--primary-bg);
    color: var(--primary);
  }
  .kit-btn.selected .kit-corners::before,
  .kit-btn.selected .kit-corners::after {
    width: 100%;
    height: 100%;
    border-color: var(--primary);
  }
</style>
