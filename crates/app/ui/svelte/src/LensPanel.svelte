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
  import AdvancedDisclosure from './AdvancedDisclosure.svelte';
  import Toggle from './Toggle.svelte';
  import Subsection from './Subsection.svelte';
  import LensSelector from './LensSelector.svelte';
  import { manualEditStore } from './lib/store-bridge.js';

  const PROFILE_MAIN = {
    path: 'lens_corrections.enable_profile_corrections',
    labelKey: 'manualEdit.lens.profileEnable',
  };
  const AUTO_SCALE = {
    path: 'lens_corrections.auto_scale',
    labelKey: 'manualEdit.lens.autoScale',
  };

  const PROFILE_ADVANCED = [
    {
      path: 'lens_corrections.distortion_amount',
      labelKey: 'manualEdit.lens.profileDistortion',
      min: 0,
      max: 100,
      step: 1,
      defaultValue: 100,
      float: true,
    },
    {
      path: 'lens_corrections.vignetting_amount',
      labelKey: 'manualEdit.lens.profileVignetting',
      min: 0,
      max: 100,
      step: 1,
      defaultValue: 100,
      float: true,
    },
  ];

  const MANUAL_MAIN = [
    {
      path: 'lens_corrections.manual.distortion',
      labelKey: 'manualEdit.lens.distortion',
      min: -100,
      max: 100,
      step: 1,
      defaultValue: 0,
      float: true,
    },
  ];

  const profileName = $derived($manualEditStore?.lensProfileName ?? null);
  const profileActive = $derived(
    !!profileName && !!$manualEditStore?.adjustments?.lens_corrections?.enable_profile_corrections,
  );
</script>

<div class="me-lens">
  <Toggle spec={PROFILE_MAIN} />
  <LensSelector />
  {#if profileActive}
    <Toggle spec={AUTO_SCALE} />
    <AdvancedDisclosure storageKey="lens.profile">
      {#snippet trigger()}
        <Subsection labelKey="manualEdit.lens.profileStrength" />
      {/snippet}
      {#each PROFILE_ADVANCED as spec (spec.path)}
        <Slider {spec} variant="develop" />
      {/each}
    </AdvancedDisclosure>
  {/if}

  <Subsection labelKey="manualEdit.lens.manualSection" />
  {#each MANUAL_MAIN as spec (spec.path)}
    <Slider {spec} variant="develop" />
  {/each}

</div>

<style>
  .me-lens {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-2xs) 0 var(--space-xs);
  }

</style>
