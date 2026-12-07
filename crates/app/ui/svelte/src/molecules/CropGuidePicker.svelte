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
  import CropGuideFigure from '../atoms/CropGuideFigure.svelte';
  import Slider from '../Slider.svelte';
  import { CROP_GUIDES } from '../lib/crop-guides.js';
  import { cropGuide, setCropGuide, setCropGuideOpacity } from '../lib/crop-guides.svelte.js';
  import { t } from '../lib/i18n.js';

  const label = (key) => t(`manualEdit.geometry.guides.${key}`);

  const STRENGTH = {
    labelKey: 'manualEdit.geometry.guideStrength',
    min: 5,
    max: 100,
    step: 5,
    defaultValue: 70,
    suffix: '%',
    read: () => Math.round(cropGuide.opacity * 100),
    commit: (value) => setCropGuideOpacity(Number(value) / 100),
  };
</script>

<div class="crop-guide-picker">
  {#each CROP_GUIDES as key (key)}
    <button
      type="button"
      class="crop-guide-option"
      class:is-active={cropGuide.key === key}
      aria-pressed={cropGuide.key === key}
      aria-label={label(key)}
      title={label(key)}
      onclick={() => setCropGuide(key)}
    >
      <CropGuideFigure guide={key} aspect={1.5} stretch frame />
    </button>
  {/each}
</div>
<Slider spec={STRENGTH} variant="develop" />

<style>
  .crop-guide-picker {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(2.6rem, 1fr));
    gap: var(--space-3xs);
  }
  .crop-guide-option {
    display: flex;
    align-items: center;
    justify-content: center;
    aspect-ratio: 3 / 2;
    padding: var(--space-2xs);
    color: var(--text-muted);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
  }
  .crop-guide-option:hover,
  .crop-guide-option:focus-visible {
    color: var(--text-bright);
    border-color: var(--border-light);
  }
  .crop-guide-option.is-active {
    color: var(--primary);
    border-color: var(--primary);
  }
</style>
