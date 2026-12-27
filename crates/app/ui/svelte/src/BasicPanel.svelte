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
  // Basic tone/colour controls, each a Slider driven by BASIC_SPECS.
  import Slider from './Slider.svelte';
  import ChromaticControls from './ChromaticControls.svelte';
  import Subsection from './Subsection.svelte';
  import AutoDevelopBar from './molecules/AutoDevelopBar.svelte';
  import WbControls from './molecules/WbControls.svelte';
  import TabStrip from './TabStrip.svelte';
  import { t } from './lib/i18n.js';
  import { manualEdit, selectReadable } from './lib/store-bridge.js';
  import { BASIC_SPECS, COLOR_SPECS } from './lib/basic-specs.js';
  import { COLORIZE_DEFAULT } from './lib/effects-state.js';
  import { sceneLight } from './lib/film-negative.svelte.js';

  // Structure is the local-laplacian engine. Every other engine shows on the
  // Clarity slider, and moving it lands on the halo-gated one.
  const sliderMode = (adj) => (adj?.clarity_mode === 'LocalLaplacian' ? 'LocalLaplacian' : 'HybridGate');
  const clarityRead = (mode) => (state) => {
    const adj = state?.adjustments;
    if (!adj) return undefined;
    return sliderMode(adj) === mode ? adj.clarity : 0;
  };
  const clarityCommit = (mode) => (value, bridge) => {
    if (sliderMode(bridge.getState().adjustments) !== mode && !value) return;
    bridge.setAdjustmentsPaths(
      [
        ['clarity_mode', mode],
        ['clarity', value],
      ],
      'clarity',
    );
  };

  const PRESENCE_MAIN = [
    { field: 'texture', labelKey: 'manualEdit.basic.texture', min: -100, max: 100, step: 1, defaultValue: 0 },
    { field: 'clarity', labelKey: 'manualEdit.basic.clarity', min: 0, max: 100, step: 1, defaultValue: 0, read: clarityRead('HybridGate'), commit: clarityCommit('HybridGate') },
    { field: 'structure', labelKey: 'manualEdit.effects.structure', min: 0, max: 100, step: 1, defaultValue: 0, read: clarityRead('LocalLaplacian'), commit: clarityCommit('LocalLaplacian') },
    { field: 'dehaze', labelKey: 'manualEdit.basic.dehaze', min: -100, max: 100, step: 1, defaultValue: 0 },
  ];

  const renderedSlice = selectReadable((state) => !sceneLight(state));
  const treatmentSlice = selectReadable((state) =>
    !state?.adjustments?.convert_to_grayscale ? 'color' : state.adjustments.colorize_grayscale ? 'toned' : 'bw',
  );
  const lockedSlice = selectReadable((state) => !state?.adjustments || !!state.loading);
  const adjustmentsSlice = selectReadable((state) => state?.adjustments);
  const rendered = $derived($renderedSlice);
  const treatment = $derived($treatmentSlice);
  const treatmentTabs = $derived(
    ['color', 'bw', 'toned'].map((key) => ({
      key,
      label: t(`manualEdit.basic.${key === 'bw' ? 'bwShort' : key}`),
      disabled: $lockedSlice,
    })),
  );
  // Toned is B&W tinted by the Colorize effect: one set of values for both
  // panels. Choosing it switches Colorize on, from sepia when the photo has no
  // tint yet; leaving it switches Colorize off again.
  function setTreatment(mode) {
    const entries = [
      ['convert_to_grayscale', mode !== 'color'],
      ['colorize_grayscale', mode === 'toned'],
    ];
    const colorize = $adjustmentsSlice?.colorize;
    if (mode === 'toned') {
      entries.push(['colorize.enabled', true]);
      if (!(Number(colorize?.saturation) > 0)) {
        entries.push(['colorize.hue', COLORIZE_DEFAULT.hue], ['colorize.saturation', COLORIZE_DEFAULT.saturation]);
      }
      if (!(Number(colorize?.strength) > 0)) entries.push(['colorize.strength', COLORIZE_DEFAULT.strength]);
    } else if (treatment === 'toned' && colorize?.enabled) {
      entries.push(['colorize.enabled', false]);
    }
    manualEdit.setAdjustmentsPaths(entries, 'convert_to_grayscale');
  }
</script>

<div class="me-basic">
  <div class="me-basic-auto">
    <AutoDevelopBar />
  </div>
  <WbControls />
  {#each BASIC_SPECS as spec (spec.field)}
    <Slider {spec} variant="develop" density="spacious" />
  {/each}
  <Subsection labelKey="manualEdit.effects.presenceSection" />
  {#each PRESENCE_MAIN as spec (spec.field)}
    <Slider {spec} variant="develop" density="spacious" />
  {/each}
  {#snippet treatmentTab(tab)}
    <span class="treatment-swatch" class:bw={tab.key === 'bw'} class:toned={tab.key === 'toned'} aria-hidden="true"></span>
    {tab.label}
  {/snippet}
  <div class="me-treatment">
    <TabStrip tabs={treatmentTabs} active={treatment} onselect={setTreatment} renderTab={treatmentTab} />
  </div>
  <ChromaticControls>
    {#each COLOR_SPECS as spec (spec.field)}
      {#if rendered && spec.field === 'chroma_contrast'}
        <span class="me-wb-feedback">{t('manualEdit.rawOnly')}</span>
      {:else}
        <Slider {spec} variant="develop" density="spacious" />
      {/if}
    {/each}
  </ChromaticControls>
</div>

<style>
  .me-basic {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-2xs) var(--space-sm) var(--space-xs);
  }
  .me-basic-auto {
    margin-bottom: var(--space-2xs);
  }
  .me-treatment {
    margin-block: var(--space-xs);
  }
  .treatment-swatch {
    width: var(--space-sm);
    height: var(--space-sm);
    flex: none;
    border-radius: 50%;
    background: conic-gradient(var(--slider-swatch-red), var(--slider-swatch-yellow), var(--slider-swatch-green), var(--slider-swatch-blue), var(--slider-swatch-red));
  }
  .treatment-swatch.bw {
    background: linear-gradient(90deg, var(--text-bright) 50%, var(--media-bg) 50%);
    border: 1px solid var(--text-muted);
  }
  .treatment-swatch.toned {
    background: linear-gradient(135deg, var(--text-bright), var(--slider-swatch-orange), var(--media-bg));
  }
  .me-wb-feedback {
    grid-column: 2 / -1;
    justify-self: end;
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.25 var(--mono);
    text-align: right;
  }
</style>
