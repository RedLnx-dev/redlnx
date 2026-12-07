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
  // While a model draws a selection, the photo dims a little and says so:
  // the wait is seen, not guessed. Late by a breath, so a quick answer does
  // not flash it; it never takes the pointer.
  import Spinner from './atoms/Spinner.svelte';
  import { maskUiState } from './lib/mask-ui-state.svelte.js';
  import { t } from './lib/i18n.js';

  let { modeActive = false } = $props();
  const shown = $derived(modeActive && maskUiState.working.length > 0);
</script>

<div class="mask-working" class:shown aria-hidden={!shown}>
  <div class="mask-working-note" role="status">
    <!-- Mounted only while shown: at opacity 0 it would still draw every frame. -->
    {#if shown}<Spinner size="var(--space-xl)" label={t('manualEdit.masks.working')} />{/if}
    <span>{t('manualEdit.masks.working')}</span>
  </div>
</div>

<style>
  .mask-working {
    position: absolute;
    inset: 0;
    z-index: 2;
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--bg) 60%, transparent);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .mask-working.shown {
    opacity: 1;
    transition-delay: 150ms;
  }
  .mask-working-note {
    display: inline-flex;
    align-items: center;
    gap: var(--space-sm);
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }
</style>
