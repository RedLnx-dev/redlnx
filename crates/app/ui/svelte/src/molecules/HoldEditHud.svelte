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
  // The lever that rides over the photo while a hold shortcut is down.
  // Presentation only: the value shown is already in the store, and the
  // bindings and maths live in hold-edit.svelte.js.
  import { holdEdit, installHoldBindings } from '../lib/hold-edit.svelte.js';
  import { LOG_STEPS, backendToLog } from '../lib/slider-mapping.js';
  import { onMount } from 'svelte';
  import { exitFade } from '../lib/motion-transitions.js';
  import { t } from '../lib/i18n.js';

  onMount(installHoldBindings);

  const active = $derived(holdEdit.active);
  const label = $derived(active ? t(active.spec.labelKey) : '');
  const progress = $derived.by(() => {
    if (!active) return 0;
    if (active.spec.mapping === 'log') return backendToLog(active.value, active.spec.min, active.spec.max) / LOG_STEPS * 100;
    const min = Number(active.spec.min);
    const span = Number(active.spec.max) - min;
    return span > 0 ? ((active.value - min) / span) * 100 : 0;
  });
  const origin = $derived.by(() => {
    if (!active) return 0;
    const min = Number(active.spec.min);
    const span = Number(active.spec.max) - min;
    if (span <= 0) return 0;
    const neutral = Number(active.spec.defaultValue ?? 0);
    if (active.spec.mapping === 'log') return backendToLog(neutral, active.spec.min, active.spec.max) / LOG_STEPS * 100;
    return ((neutral - min) / span) * 100;
  });
  const shown = $derived.by(() => {
    if (!active) return '';
    const step = Number(active.spec.step) || 1;
    const decimals = step < 1 ? String(step).split('.')[1]?.length ?? 1 : 0;
    return active.value.toFixed(decimals);
  });
</script>

{#if active}
  <div
    class="hold-hud"
    transition:exitFade
    style:--hold-x={`${active.origin.x}px`}
    style:--hold-y={`${active.origin.y}px`}
    role="status"
    aria-live="off"
  >
    <div class="hold-hud-head">
      <span class="hold-hud-name">{label}</span>
      <span class="hold-hud-value">{shown}{active.spec.suffix ?? ''}</span>
    </div>
    <div class="hold-hud-track" style:--hold-progress={`${progress}%`} style:--hold-origin={`${origin}%`}>
      <span class="hold-hud-fill"></span>
    </div>
  </div>
{/if}

<style>
  .hold-hud {
    --hold-width: calc(var(--space-xl) * 7);
    position: fixed;
    left: clamp(calc(var(--hold-width) / 2 + var(--space-sm)), var(--hold-x), calc(100vw - var(--hold-width) / 2 - var(--space-sm)));
    top: clamp(calc(var(--space-xl) * 3), var(--hold-y), calc(100vh - var(--space-sm)));
    z-index: var(--z-float);
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    width: var(--hold-width);
    box-sizing: border-box;
    padding: var(--space-sm);
    background: var(--overlay-chip-bg-soft);
    backdrop-filter: blur(var(--cover-backdrop-blur));
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius);
    color: var(--overlay-chip-text);
    pointer-events: none;
    transform: translate(calc(-50% + 0px), calc(-100% - var(--space-sm)));
  }
  .hold-hud-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-sm);
  }
  .hold-hud-name {
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
  }
  .hold-hud-value {
    font: 600 var(--fs-sm) / 1 var(--mono);
    color: var(--overlay-chip-text);
  }
  .hold-hud-track {
    position: relative;
    height: var(--slider-track-size);
    background: var(--overlay-track-bg);
  }
  .hold-hud-fill {
    position: absolute;
    top: 0;
    bottom: 0;
    left: min(var(--hold-progress), var(--hold-origin));
    width: max(
      calc(var(--hold-progress) - var(--hold-origin)),
      calc(var(--hold-origin) - var(--hold-progress))
    );
    background: var(--primary);
  }
</style>
