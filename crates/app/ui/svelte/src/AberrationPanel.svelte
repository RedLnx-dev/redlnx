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
  // Colour fringing is judged at 100% beside sharpening and noise, so it lives
  // in Edit after Detail; Geometry keeps what changes the image's shape. The
  // lens profile's own CA scale is here too, with the other CA controls, and
  // needs the profile chosen in Geometry to act.
  import Slider from './Slider.svelte';
  import AdvancedDisclosure from './AdvancedDisclosure.svelte';
  import Toggle from './Toggle.svelte';
  import Subsection from './Subsection.svelte';
  import HueRange from './molecules/HueRange.svelte';
  import { selectReadable } from './lib/store-bridge.js';

  const AUTO_CA = {
    path: 'lens_corrections.chromatic_aberration.remove_chromatic_aberration',
    labelKey: 'manualEdit.lens.removeChromaticAberration',
  };

  const AUTO_DEFRINGE = {
    path: 'lens_corrections.defringe.automatic',
    labelKey: 'manualEdit.detail.defringeAuto',
  };

  const PROFILE_CA = {
    path: 'lens_corrections.profile_ca_scale',
    labelKey: 'manualEdit.lens.profileCa',
    min: 0,
    max: 100,
    step: 1,
    defaultValue: 100,
    float: true,
  };

  const CA_MANUAL = [
    {
      path: 'lens_corrections.chromatic_aberration.red_cyan',
      labelKey: 'manualEdit.lens.caRedCyan',
      min: -100,
      max: 100,
      step: 1,
      defaultValue: 0,
      float: true,
    },
    {
      path: 'lens_corrections.chromatic_aberration.blue_yellow',
      labelKey: 'manualEdit.lens.caBlueYellow',
      min: -100,
      max: 100,
      step: 1,
      defaultValue: 0,
      float: true,
    },
  ];

  const DEFRINGE = [
    { amount: { path: 'lens_corrections.defringe.purple_amount', labelKey: 'manualEdit.detail.defringePurpleAmount', min: 0, max: 100, step: 1, defaultValue: 0, float: true, enablePath: 'lens_corrections.defringe.enable_purple', trackClass: 'me-defringe-purple-gradient' }, hue: { lowPath: 'lens_corrections.defringe.purple_hue_low', highPath: 'lens_corrections.defringe.purple_hue_high', labelKey: 'manualEdit.detail.defringePurpleHue', lowLabelKey: 'manualEdit.detail.defringePurpleHueLo', highLabelKey: 'manualEdit.detail.defringePurpleHueHi', defaults: [30, 70], minSpan: 10, trackClass: 'me-defringe-purple-hue' } },
    { amount: { path: 'lens_corrections.defringe.green_amount', labelKey: 'manualEdit.detail.defringeGreenAmount', min: 0, max: 100, step: 1, defaultValue: 0, float: true, enablePath: 'lens_corrections.defringe.enable_green', trackClass: 'me-defringe-green-gradient' }, hue: { lowPath: 'lens_corrections.defringe.green_hue_low', highPath: 'lens_corrections.defringe.green_hue_high', labelKey: 'manualEdit.detail.defringeGreenHue', lowLabelKey: 'manualEdit.detail.defringeGreenHueLo', highLabelKey: 'manualEdit.detail.defringeGreenHueHi', defaults: [40, 60], minSpan: 10, trackClass: 'me-defringe-green-hue' } },
  ];

  const profileActive = selectReadable(
    (state) =>
      !!state?.lensProfileName &&
      !!state?.adjustments?.lens_corrections?.enable_profile_corrections,
  );
</script>

<div class="me-aberration">
  <Subsection labelKey="manualEdit.detail.defringeSection" />
  <Toggle spec={AUTO_DEFRINGE} />
  {#each DEFRINGE as section (section.amount.path)}
    <Slider spec={section.amount} variant="develop" />
    <HueRange spec={section.hue} />
  {/each}

  <div class="me-aberration-lateral">
    {#if $profileActive}
      <Slider spec={PROFILE_CA} variant="develop" />
    {/if}
    <AdvancedDisclosure storageKey="lens.ca">
      {#snippet trigger()}
        <Toggle spec={AUTO_CA} />
      {/snippet}
      {#each CA_MANUAL as spec (spec.path)}
        <Slider {spec} variant="develop" />
      {/each}
    </AdvancedDisclosure>
  </div>
</div>

<style>
  .me-aberration {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-2xs) var(--space-sm) var(--space-xs);
  }
  .me-aberration-lateral {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    margin-top: var(--space-xs);
  }
</style>
