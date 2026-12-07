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
  import Subsection from './Subsection.svelte';
  import NativePointColorControl from './NativePointColorControl.svelte';
  import MaskCurveControl from './MaskCurveControl.svelte';
  import { maskData, maskId } from './lib/masks.js';
  import { findMask } from './lib/mask-tree.js';
  import { wheelHueRamp, wheelSaturationRamp } from './lib/color-grading.js';

  let { mask, onupdate } = $props();
  const id = $derived(maskId(mask));

  // The render reuses the global operator for a local lever
  // (`masks_local_ops.rs`), so it gets the same track. Ranges differ (local
  // temperature/tint are relative, -100..+100, not Kelvin), so the specs are
  // not those of `lib/basic-specs.js`.
  const GROUPS = [
    {
      labelKey: 'manualEdit.masks.toneAdjustments',
      fields: [
        { field: 'temperature', min: -100, max: 100, trackClass: 'me-temperature-gradient' },
        { field: 'tint', min: -100, max: 100, trackClass: 'me-tint-gradient' },
        {
          field: 'exposure',
          min: -5,
          max: 5,
          step: 0.01,
          suffix: ' EV',
          rangeRamp: 'var(--tone-zone-track)',
          trackBold: true,
        },
        { field: 'contrast', min: -100, max: 100 },
        { field: 'highlights', min: -100, max: 100 },
        { field: 'shadows', min: -100, max: 100 },
        { field: 'whites', min: -100, max: 100 },
        { field: 'blacks', min: -100, max: 100 },
      ],
    },
    {
      labelKey: 'manualEdit.masks.presenceAdjustments',
      fields: [
        { field: 'clarity', min: -100, max: 100 },
        { field: 'texture', min: -100, max: 100 },
        { field: 'dehaze', min: -100, max: 100 },
      ],
    },
    {
      labelKey: 'manualEdit.masks.colorAdjustments',
      fields: [
        { field: 'vibrance', min: -100, max: 100, trackClass: 'me-saturation-gradient' },
        { field: 'saturation', min: -100, max: 100, trackClass: 'me-saturation-gradient' },
        { field: 'hue_shift', min: -100, max: 100, rangeRamp: wheelHueRamp() },
        { field: 'toning_hue', min: 0, max: 360, rangeRamp: wheelHueRamp() },
        { field: 'toning_saturation', min: 0, max: 100, toningRamp: true },
      ],
    },
    {
      labelKey: 'manualEdit.masks.detailAdjustments',
      fields: [
        { field: 'sharpness', min: 0, max: 100 },
        { field: 'noise_reduction', min: 0, max: 100 },
        { field: 'moire', min: 0, max: 100 },
        { field: 'defringe', min: 0, max: 100 },
        { field: 'grain', min: -100, max: 100 },
      ],
    },
  ];

  function readField(state, field) {
    const entry = findMask(state?.adjustments?.masks ?? [], id);
    return maskData(entry)?.adjustments?.[field];
  }

  function spec(entry) {
    const { field, min, max, step = 1 } = entry;
    return {
      labelKey: `manualEdit.masks.adjustments.${field}`,
      min,
      max,
      step,
      defaultValue: 0,
      float: step < 1,
      suffix: entry.suffix ?? '',
      trackClass: entry.trackClass,
      trackBold: entry.trackBold,
      // Toning saturation tints toward the hue its sibling slider picked.
      rangeRamp: entry.toningRamp
        ? wheelSaturationRamp(maskData(mask)?.adjustments?.toning_hue)
        : entry.rangeRamp,
      read: (state) => readField(state, field),
      commit: (value) => onupdate?.(`adjustments.${field}`, value),
    };
  }
</script>

<div class="mask-adjustments">
  {#each GROUPS as group (group.labelKey)}
    <section class="mask-adjustment-group">
      <Subsection labelKey={group.labelKey} />
      {#each group.fields as entry (entry.field)}
        <Slider spec={spec(entry)} variant="develop" density="spacious" />
      {/each}
      <!-- Sampled colour belongs to Color; skin is fixed from Retouch. -->
      {#if group.labelKey === 'manualEdit.masks.colorAdjustments'}
        <NativePointColorControl {mask} {onupdate} />
      {/if}
    </section>
  {/each}
  <MaskCurveControl {mask} {onupdate} />
</div>

<style>
  /* The Edit panel's rhythm: rows a step apart, groups well apart. */
  .mask-adjustments {
    display: grid;
    gap: var(--space-md);
  }
  .mask-adjustments :global(.me-slider) {
    --me-value-w: 8.5ch;
  }
  .mask-adjustment-group {
    display: grid;
    gap: var(--space-3xs);
  }
</style>
