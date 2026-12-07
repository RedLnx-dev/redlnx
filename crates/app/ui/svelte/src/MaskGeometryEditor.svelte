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
  import Slider from './Slider.svelte';
  import Dropdown from './Dropdown.svelte';
  import CloseButton from './atoms/CloseButton.svelte';
  import MaskRangeControls from './molecules/MaskRangeControls.svelte';
  import { maskData, maskId, maskType } from './lib/masks.js';
  import { findMask, MASK_COMBINATION_MODES } from './lib/mask-tree.js';
  import { maskUiState, openMaskRefine } from './lib/mask-ui-state.svelte.js';
  import { t } from './lib/i18n.js';

  // `tool`: the mask's own controls; `refining`: its edge refinement, opened
  // from the mask's menu.
  let { mask, tool = true, refining = false, onupdate, onreplace } = $props();

  const id = $derived(maskId(mask));
  const type = $derived(maskType(mask));
  const data = $derived(maskData(mask));
  const isRange = $derived(type === 'Range');

  function current(state, path) {
    const entry = findMask(state?.adjustments?.masks ?? [], id);
    return path.split('.').reduce((value, key) => value?.[key], maskData(entry));
  }

  function slider(path, labelKey, min, max, step = 1, defaultValue = 0) {
    return {
      labelKey,
      min,
      max,
      step,
      defaultValue,
      float: step < 1,
      read: (state) => current(state, path),
      commit: (value) => onupdate?.(path, value),
    };
  }
</script>

<div class="mask-geometry">
  {#if tool}
  {#if isRange}
    <MaskRangeControls {mask} view={maskUiState.overlay || maskUiState.overlayHold} />
  {:else if type === 'Combined'}
    <Dropdown
      spec={{
        labelKey: 'manualEdit.masks.combinationMode',
        options: [...MASK_COMBINATION_MODES, ...(data.mode === 'Overlap' ? ['Overlap'] : [])]
          .map((value) => ({ value, labelKey: `manualEdit.masks.modes.${value}` })),
      }}
      value={data.mode}
      onchange={(value) => onupdate?.('mode', value)}
    />
  {/if}
  {/if}


  {#if refining}
    <section class="mask-refine" aria-label={t('manualEdit.masks.refineEdges')}>
      <header>
        <span class="advanced-title">{t('manualEdit.masks.refineEdges')}</span>
        <CloseButton label={t('common.close')} onclick={() => openMaskRefine('')} />
      </header>
      {#if ['Brush', 'Radial', 'Linear', 'DepthRange'].includes(type)}
        <Slider spec={{ ...slider('adjustments.selection_refinement.feather_pct', 'manualEdit.masks.edgeSoftness', 0, 5, 0.1, 0), suffix: '%' }} variant="develop" />
      {/if}
      <Slider spec={{ ...slider('adjustments.selection_refinement.expand_pct', 'manualEdit.masks.expandSelection', -5, 5, 0.1, 0), suffix: '%' }} variant="develop" />
      <Slider spec={{ ...slider('adjustments.selection_refinement.border_pct', 'manualEdit.masks.borderSelection', 0, 5, 0.1, 0), suffix: '%' }} variant="develop" />
      {#if isRange}
        <Slider spec={slider('refinement', 'manualEdit.masks.refinement', 0, 100, 1, 50)} variant="develop" />
      {/if}
    </section>
  {/if}
</div>

<style>
  .mask-geometry {
    display: grid;
    gap: var(--space-3xs);
  }
  .advanced-title {
    color: var(--text);
    font: 600 var(--fs-xs) / 1.4 var(--mono);
  }
  .mask-refine {
    display: grid;
    gap: var(--space-3xs);
  }
  .mask-refine header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
</style>
