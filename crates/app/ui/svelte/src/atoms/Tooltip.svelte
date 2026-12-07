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
  import { portal } from '../lib/portal.js';
  import { watchFloating } from '../lib/floating-layer.js';

  const HOVER_DELAY_MS = 1000;

  let { text, placement = 'top', delay = HOVER_DELAY_MS, children } = $props();
  let root = $state(null);
  let bubble = $state(null);
  let visible = $state(false);
  let showTimer = null;

  function clearShowTimer() {
    if (showTimer === null) return;
    clearTimeout(showTimer);
    showTimer = null;
  }

  function showOnHover() {
    clearShowTimer();
    showTimer = setTimeout(() => {
      visible = true;
      showTimer = null;
    }, delay);
  }

  function hideOnLeave() {
    clearShowTimer();
    visible = false;
  }

  function hideOnBlur(event) {
    clearShowTimer();
    if (!root?.contains(event.relatedTarget)) visible = false;
  }

  $effect(() => {
    if (!visible || !root || !bubble) return;
    return watchFloating(root, bubble, placement);
  });

  $effect(() => clearShowTimer);
</script>

<span
  bind:this={root}
  class="kit-tooltip"
  role="presentation"
  onpointerenter={showOnHover}
  onpointerleave={hideOnLeave}
  onfocusin={() => (visible = true)}
  onfocusout={hideOnBlur}
>
  {@render children?.()}
</span>

{#if visible}
  <span bind:this={bubble} class="kit-tooltip-bubble" data-placement={placement} role="tooltip" use:portal>{text}</span>
{/if}

<style>
  .kit-tooltip {
    display: inline-flex;
    align-items: center;
    min-width: 0;
  }
  .kit-tooltip-bubble {
    position: fixed;
    z-index: calc(var(--z-modal) + 1);
    top: 0;
    left: 0;
    width: max-content;
    max-width: 18rem;
    padding: var(--space-xs) var(--space-sm);
    color: var(--text);
    background: var(--bg-input);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    box-shadow: var(--tooltip-shadow);
    font: var(--fs-xs) / 1.5 var(--mono);
    pointer-events: none;
    transform-origin: bottom center;
    animation: tooltip-in var(--dur-tooltip) var(--ease-out);
  }
  .kit-tooltip-bubble[data-placement^='bottom'] { transform-origin: top center; }
  .kit-tooltip-bubble[data-placement='left'] { transform-origin: center right; }
  .kit-tooltip-bubble[data-placement^='right'] { transform-origin: center left; }
  /* Grows from the trigger side; `scale` leaves the positioning untouched. */
  @keyframes tooltip-in {
    from {
      opacity: 0;
      scale: var(--motion-press);
    }
  }
</style>
