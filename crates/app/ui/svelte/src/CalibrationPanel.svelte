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
  import ChromaticControls from './ChromaticControls.svelte';
  import { t } from './lib/i18n.js';

  const CALIBRATION_MAIN = { path: 'calibration.shadows.tint', labelKey: 'manualEdit.calibration.shadowTint', min: -100, max: 100, step: 1, defaultValue: 0, float: true };
  // Grouped per primary: a "Red" heading over Hue and Saturation reads in
  // pairs and keeps every label whole, where "Red Hue" / "Red Saturation"
  // truncated in a narrow rail.
  const CHANNELS = ['red', 'green', 'blue'].map((key) => ({
    key,
    nameKey: `manualEdit.hsl.color.${key}`,
    specs: [
      { path: `calibration.${key}_hue`, labelKey: 'manualEdit.colorGrading.hue', min: -100, max: 100, step: 1, defaultValue: 0, float: true },
      { path: `calibration.${key}_saturation`, labelKey: 'manualEdit.colorGrading.saturation', min: -100, max: 100, step: 1, defaultValue: 0, float: true },
    ],
  }));
</script>

<div class="me-calibration">
  <ChromaticControls>
    {#each CHANNELS as channel (channel.key)}
      <div class="me-cal-channel">
        <span class="me-cal-head">
          <span class="me-cal-swatch {channel.key}" aria-hidden="true"></span>
          {t(channel.nameKey)}
        </span>
        {#each channel.specs as spec (spec.path)}
          <Slider {spec} variant="develop" />
        {/each}
      </div>
    {/each}
    <div class="me-cal-tint">
      <Slider spec={CALIBRATION_MAIN} variant="develop" />
    </div>
  </ChromaticControls>
</div>

<style>
  .me-calibration {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-2xs) var(--space-sm) var(--space-xs);
  }
  .me-cal-channel {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
  }
  .me-cal-head {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    margin-top: var(--space-xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    font-weight: 600;
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }
  .me-cal-channel:first-child .me-cal-head {
    margin-top: 0;
  }
  .me-cal-tint {
    margin-top: var(--space-xs);
  }
  .me-cal-swatch {
    width: var(--space-xs);
    height: var(--space-xs);
    flex: none;
    border-radius: var(--radius-sm);
  }
  .me-cal-swatch.red {
    background: var(--slider-swatch-calibration-red);
  }
  .me-cal-swatch.green {
    background: var(--slider-swatch-calibration-green);
  }
  .me-cal-swatch.blue {
    background: var(--slider-swatch-calibration-blue);
  }
</style>
