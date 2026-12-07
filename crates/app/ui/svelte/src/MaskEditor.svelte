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
  import MaskAdjustmentsEditor from './MaskAdjustmentsEditor.svelte';
  import MaskGeometryEditor from './MaskGeometryEditor.svelte';
  import { maskId, maskKind, maskType } from './lib/masks.js';
  import { hideOverlayOnAdjust, maskUiState } from './lib/mask-ui-state.svelte.js';

  // What a smart mask selects is chosen on the photo (the mask bar); the panel
  // keeps the tools with no place there yet, the edge refinement asked for
  // from the mask's menu and, for a mask, its adjustments. A component has no
  // adjustments of its own: the mask holding it does.
  const TOOL_TYPES = new Set(['Range', 'Combined']);
  let { mask, onupdate, onreplace, isComponent = false } = $props();
  // A luminance range is shaped on the mask bar.
  const tool = $derived(TOOL_TYPES.has(maskType(mask)) && maskKind(mask) !== 'LuminanceRange');
  const refining = $derived(maskUiState.refineId === maskId(mask));
</script>

{#if tool || refining || !isComponent}
  <div class="mask-editor">
    {#if tool || refining}
      <MaskGeometryEditor {mask} {tool} {refining} {onupdate} {onreplace} />
    {/if}
    {#if !isComponent}
      <div class="mask-adjustments" use:hideOverlayOnAdjust><MaskAdjustmentsEditor {mask} {onupdate} /></div>
    {/if}
  </div>
{/if}

<style>
  .mask-editor {
    display: grid;
    min-width: 0;
    gap: var(--space-md);
    padding: var(--space-sm) var(--space-sm) var(--space-md);
    border-top: 1px solid var(--border-light);
  }
  .mask-adjustments { display: contents; }
  /* The Edit panel's label column; a longer translation wraps. */
  .mask-editor :global(.me-slider-label-text) {
    white-space: normal;
    overflow-wrap: anywhere;
    line-height: 1.35;
  }
</style>
