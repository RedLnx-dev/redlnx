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
  import MaskFamilyList from './MaskFamilyList.svelte';
  import Button from '../atoms/Button.svelte';
  import { portal } from '../lib/portal.js';
  import { watchFloating } from '../lib/floating-layer.js';
  import { menuReveal } from '../lib/menu-reveal.js';
  import { t } from '../lib/i18n.js';

  let { onadd, labelKey = 'manualEdit.masks.add', mode = 'Add' } = $props();
  let open = $state(false);
  let root = $state(null);
  let panel = $state(null);

  $effect(() => {
    if (!open) return;
    const onDown = (event) => {
      if (!root?.contains(event.target) && !panel?.contains(event.target)) open = false;
    };
    const onKey = (event) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      open = false;
    };
    document.addEventListener('pointerdown', onDown, true);
    document.addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('pointerdown', onDown, true);
      document.removeEventListener('keydown', onKey, true);
    };
  });

  $effect(() => {
    if (!open || !root || !panel) return;
    return watchFloating(root, panel, 'top');
  });

  function choose(type) {
    open = false;
    onadd?.(type);
  }
</script>

<div class="mask-add" bind:this={root}>
  <Button variant="primary" size="lg" block aria-haspopup="menu" aria-expanded={open} onclick={() => (open = !open)}>
    <svg class="mask-add-icon" viewBox="0 0 16 16" aria-hidden="true">
      {#if mode === 'Intersect'}
        <path d="M6 3a5 5 0 0 1 0 10M10 3a5 5 0 0 0 0 10" />
      {:else}
        <path d={mode === 'Subtract' ? 'M3 8h10' : 'M8 3v10M3 8h10'} />
      {/if}
    </svg>
    <span>{t(labelKey)}</span>
  </Button>
  {#if open}
    <div
      class="mask-add-panel"
      bind:this={panel}
      role="menu"
      use:portal
      transition:menuReveal={{ offset: 4 }}
    >
      <MaskFamilyList onpick={choose} />
    </div>
  {/if}
</div>

<style>
  .mask-add {
    position: relative;
  }
  .mask-add-icon {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
  }
  .mask-add-panel {
    position: fixed;
    top: 0;
    left: 0;
    z-index: var(--z-float);
    display: grid;
    min-width: calc(var(--space-xl) * 5.5);
    padding: var(--space-2xs);
    background: var(--bg-elevated);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    box-shadow: var(--tooltip-shadow);
  }
</style>
