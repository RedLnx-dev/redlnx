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
  // A tile of the Smart view's detail grid: its glyph and name switch the tool,
  // a mode strip sits at the end of the head, the control below.
  let {
    name, on = false, smart = false, disabled = false, inert = false, label, title = label,
    ontoggle, glyph, tabs, tabsTitle = null, children,
  } = $props();
</script>

<div class="mood-detail-tile" class:is-on={on} class:is-smart={smart} role="group" aria-label={name}>
  <div class="mood-detail-head">
    <button
      type="button"
      class="mood-detail-toggle"
      {disabled}
      aria-pressed={on}
      aria-label={label}
      {title}
      onclick={ontoggle}
    >
      <svg class="mood-detail-glyph" viewBox="0 0 16 16" aria-hidden="true">{@render glyph()}</svg>
      <span class="mood-detail-name">{name}</span>
    </button>
    <div class="mood-detail-tabs" title={tabsTitle}>{@render tabs()}</div>
  </div>
  <div class="mood-detail-slider" class:is-inert={inert} {inert}>{@render children()}</div>
</div>

<style>
  .mood-detail-tile {
    --tile-ink: var(--text-muted);
    --tile-burn: 0%;
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    min-width: 0;
    padding: var(--space-3xs) var(--space-2xs);
    background: linear-gradient(
      115deg,
      var(--bg-input) 45%,
      color-mix(in srgb, var(--primary) var(--tile-burn), var(--bg-input))
    );
    border: 1px solid var(--border);
    border-radius: var(--radius);
    transition: border-color var(--dur-base) var(--ease-out);
  }
  .mood-detail-tile.is-on {
    --tile-ink: var(--primary);
    --tile-burn: 16%;
    border-color: var(--primary-border);
  }
  .mood-detail-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .mood-detail-toggle {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-3xs);
    height: var(--space-lg);
    padding: 0 var(--space-3xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--tile-ink);
    cursor: pointer;
  }
  .mood-detail-name {
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
    font-weight: 600;
    letter-spacing: var(--track-tight);
    text-transform: uppercase;
    white-space: nowrap;
  }
  .mood-detail-toggle:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .mood-detail-toggle:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .mood-detail-glyph {
    width: var(--space-sm);
    height: var(--space-sm);
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linejoin: round;
    transition:
      stroke var(--dur-fast) var(--ease-hover),
      transform var(--dur-base) var(--ease-out);
  }
  .mood-detail-glyph :global(.core) {
    fill: currentColor;
    stroke: none;
  }
  .mood-detail-tile.is-on.is-smart .mood-detail-glyph {
    transform: scale(1.1);
  }
  .mood-detail-tabs {
    flex: 0 1 auto;
    min-width: 0;
  }
  .mood-detail-tabs :global(.me-tabstrip-tab) {
    padding: var(--space-3xs) var(--space-2xs);
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
    letter-spacing: var(--track-tight);
    text-transform: uppercase;
  }
  .mood-detail-slider {
    min-width: 0;
  }
  .mood-detail-slider.is-inert {
    opacity: 0.4;
  }
  .mood-detail-slider :global(.me-slider) {
    --me-value-w: 3.5ch;
  }
</style>
