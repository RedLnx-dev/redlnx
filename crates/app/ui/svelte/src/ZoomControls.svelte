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
  import { t } from './lib/i18n.js';

  let { zoom = 1, ready = false, onfit, onone, onstep } = $props();

  const percent = $derived(Math.round(zoom * 100));
  const atOneToOne = $derived(Math.abs(zoom - 1) < 0.005);
</script>

<div class="zoom-controls">
  <div class="zoom-modes">
    <button type="button" class="zoom-mode" disabled={!ready} onclick={onfit}>
      {t('manualEdit.zoom.fit')}
    </button>
    <button
      type="button"
      class="zoom-mode"
      class:active={atOneToOne}
      disabled={!ready}
      onclick={onone}
    >
      {t('manualEdit.zoom.oneToOne')}
    </button>
  </div>

  <div class="zoom-steps">
    <button
      type="button"
      class="zoom-step"
      disabled={!ready}
      aria-label={t('manualEdit.zoom.out')}
      onclick={() => onstep?.(-1)}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="M3.5 8h9" />
      </svg>
    </button>
    <output class="zoom-readout" aria-live="polite">
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <circle cx="7" cy="7" r="4.2" />
        <path d="M10.2 10.2 13.5 13.5" />
      </svg>
      {percent}%
    </output>
    <button
      type="button"
      class="zoom-step"
      disabled={!ready}
      aria-label={t('manualEdit.zoom.in')}
      onclick={() => onstep?.(1)}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="M8 3.5v9M3.5 8h9" />
      </svg>
    </button>
  </div>
</div>

<style>
  .zoom-controls {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
    min-width: 0;
    padding-inline: var(--space-2xs);
  }

  /* Two borderless pills, one per job (fit modes, zoom steps): the buttons are
     flat inside, so the row reads as two controls instead of five boxes. */
  .zoom-modes,
  .zoom-steps {
    display: flex;
    align-items: center;
    min-width: 0;
    height: var(--space-lg);
    padding-inline: var(--space-3xs);
    border-radius: var(--radius);
    background: var(--bg-input);
  }

  .zoom-mode {
    height: 100%;
    padding: 0 var(--space-2xs);
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    cursor: pointer;
  }

  .zoom-mode:hover:enabled,
  .zoom-step:hover:enabled {
    color: var(--text-bright);
  }

  .zoom-mode.active {
    color: var(--primary);
  }

  .zoom-step {
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .zoom-mode:focus-visible,
  .zoom-step:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  .zoom-mode:disabled,
  .zoom-step:disabled {
    cursor: not-allowed;
    opacity: 0.4;
  }

  /* The percentage is a READING, not a control: no hover, brighter than the
     flat steps around it, and it carries the lens glyph. */
  .zoom-readout {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    min-width: calc(var(--space-xl) * 1.8);
    justify-content: center;
    color: var(--text);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
  }
</style>
