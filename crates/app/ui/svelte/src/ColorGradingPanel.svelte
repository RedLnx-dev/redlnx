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
  import { t } from './lib/i18n.js';
  import Button from './atoms/Button.svelte';
  import AdvancedDisclosure from './AdvancedDisclosure.svelte';
  import ColorGradingIcon from './atoms/ColorGradingIcon.svelte';
  import { onDestroy } from 'svelte';
  import LuminanceArc from './LuminanceArc.svelte';
  import MoodWheel from './motion/MoodWheel.svelte';
  import Slider from './Slider.svelte';
  import Subsection from './Subsection.svelte';
  import ColoristSkinGuard from './molecules/ColoristSkinGuard.svelte';
  import {
    GRADING_WHEELS,
    ZONE_WHEELS,
    clampGradingValue,
    resetColorGrading,
    wheelHueRamp,
    wheelSaturationRamp,
  } from './lib/color-grading.js';
  import { beginDevelopDrag, endDevelopDrag } from './lib/develop-drag.js';
  import { manualEdit, manualEditStore, selectReadable } from './lib/store-bridge.js';
  import { GLIDE } from './lib/glide-meta.js';

  const WHEEL_GESTURE = 'color-wheel';
  const HUE_RAMP = wheelHueRamp();
  const zoneOf = (region) => region.replace('_tint', '');
  const regionOf = (zone) => `${zone}_tint`;

  const STORAGE_KEY = 'redlnx.manualEdit.colorGrading.activeWheel';
  const MIXING_MAIN = {
    field: 'color_grading_blending',
    labelKey: 'manualEdit.colorGrading.blending',
    min: 0,
    max: 100,
    step: 1,
    defaultValue: 0,
  };
  const MIXING_ADVANCED = {
    field: 'split_toning_balance',
    labelKey: 'manualEdit.colorGrading.balance',
    min: -100,
    max: 100,
    step: 1,
    defaultValue: 0,
  };

  let activeRegion = $state(readActiveRegion());
  const colorLocked = $derived(Boolean($manualEditStore?.adjustments?.convert_to_grayscale && !$manualEditStore.adjustments.colorize_grayscale));
  // The four wheels' nodes: a write replaces the node it touches, so the wheel
  // repaints on a grading change and not on every other slider's.
  const wheelNodes = selectReadable(
    (state) => GRADING_WHEELS.map(({ region }) => state?.adjustments?.[region]),
    (a, b) => a.every((node, index) => node === b[index]),
  );
  // Each wheel as the point the surface draws: saturation out from the centre,
  // hue counter-clockwise from the right.
  const wheelPoints = $derived(
    Object.fromEntries(
      GRADING_WHEELS.map(({ region }, index) => {
        const angle = (Number($wheelNodes[index]?.hue ?? 0) * Math.PI) / 180;
        const radius = Number($wheelNodes[index]?.saturation ?? 0);
        return [zoneOf(region), [radius * Math.cos(angle), radius * Math.sin(angle)]];
      }),
    ),
  );
  const activeHue = $derived(
    Number($wheelNodes[GRADING_WHEELS.findIndex(({ region }) => region === activeRegion)]?.hue ?? 0),
  );
  const colorSpecs = $derived([
    { path: `${activeRegion}.hue`, labelKey: 'manualEdit.colorGrading.hue', min: 0, max: 360, step: 1, defaultValue: 0, rangeRamp: HUE_RAMP },
    { path: `${activeRegion}.saturation`, labelKey: 'manualEdit.colorGrading.saturation', min: 0, max: 100, step: 1, defaultValue: 0, rangeRamp: wheelSaturationRamp(activeHue) },
  ]);
  const luminanceSpec = $derived(
    { path: `${activeRegion}.luminance`, labelKey: 'manualEdit.colorGrading.luminance', min: -100, max: 100, step: 1, defaultValue: 0 },
  );

  // A drag or a held arrow key on the wheel is one history step and one
  // interactive render gesture, opened by its first sample.
  let wheelGesture = null;
  function wheelInput({ zone, point: [x, y] }) {
    const region = regionOf(zone);
    if (wheelGesture !== region) {
      endWheelGesture();
      wheelGesture = region;
      manualEdit.beginAdjustmentHistoryGesture(region);
      beginDevelopDrag(WHEEL_GESTURE, region);
    }
    const node = manualEdit.getState()?.adjustments?.[region];
    const hue = clampGradingValue('hue', ((Math.atan2(y, x) * 180) / Math.PI + 360) % 360);
    const saturation = clampGradingValue('saturation', Math.hypot(x, y));
    if (node?.hue === hue && node?.saturation === saturation) return;
    manualEdit.setAdjustmentsPath(region, { ...node, hue, saturation });
  }
  function endWheelGesture() {
    if (!wheelGesture) return;
    manualEdit.endAdjustmentHistoryGesture(wheelGesture);
    wheelGesture = null;
    endDevelopDrag(WHEEL_GESTURE);
  }
  onDestroy(endWheelGesture);
  const gradingModified = $derived.by(() => {
    const adjustments = $manualEditStore?.adjustments;
    if (!adjustments) return false;
    if ((adjustments.color_grading_blending ?? 0) !== 0) return true;
    if ((adjustments.split_toning_balance ?? 0) !== 0) return true;
    return GRADING_WHEELS.some(({ region }) => {
      const wheel = adjustments[region];
      return wheel && (
        (wheel.hue ?? 0) !== 0 ||
        (wheel.saturation ?? 0) !== 0 ||
        (wheel.luminance ?? 0) !== 0
      );
    });
  });
  // Blending and Balance shape the per-zone weights; the Global wheel applies
  // at weight 1.0, so only the three zone wheels make them live.
  // `saturation || luminance` is the operator's own `is_active`.
  const mixingInert = $derived.by(() => {
    const adjustments = $manualEditStore?.adjustments;
    if (!adjustments) return true;
    return !ZONE_WHEELS.some(({ region }) => {
      const wheel = adjustments[region];
      return wheel && ((wheel.saturation ?? 0) !== 0 || (wheel.luminance ?? 0) !== 0);
    });
  });

  function readActiveRegion() {
    try {
      const stored = localStorage.getItem(STORAGE_KEY);
      return GRADING_WHEELS.some(({ region }) => region === stored)
        ? stored
        : GRADING_WHEELS[0].region;
    } catch (_) {
      return GRADING_WHEELS[0].region;
    }
  }

  function selectWheel(region) {
    activeRegion = region;
    try {
      localStorage.setItem(STORAGE_KEY, region);
    } catch (_) {
      return;
    }
  }

  function resetGrading() {
    const adjustments = $manualEditStore?.adjustments;
    if (!adjustments) return;
    const reset = resetColorGrading(adjustments);
    if (adjustments.convert_to_grayscale && !adjustments.colorize_grayscale) {
      for (const { region } of GRADING_WHEELS) {
        reset[region] = { ...adjustments[region], luminance: 0 };
      }
    }
    manualEdit.setAdjustments(reset, GLIDE);
  }
</script>

<div class="me-grading">
  <div class="me-grading-wheel">
    <MoodWheel
      value={wheelPoints}
      zone={zoneOf(activeRegion)}
      disabled={colorLocked}
      decimals={1}
      oninput={wheelInput}
      oncommit={endWheelGesture}
      onzone={(zone) => selectWheel(regionOf(zone))}
    />
    <div class="me-grading-luma"><LuminanceArc region={activeRegion} /></div>
    <div class="me-grading-reset">
      <Button
        variant="ghost"
        size="sm"
        disabled={!gradingModified}
        onclick={resetGrading}
        aria-label={t('manualEdit.colorGrading.reset')}
      ><ColorGradingIcon kind="reset" /></Button>
    </div>
  </div>

  <div class="me-grading-values">
    <div class="me-grading-color" class:is-locked={colorLocked} inert={colorLocked}>
      {#each colorSpecs as spec (spec.path)}
        <Slider {spec} variant="develop" />
      {/each}
    </div>
    {#key luminanceSpec.path}
      <Slider spec={luminanceSpec} variant="develop" />
    {/key}
  </div>

  <Subsection labelKey="manualEdit.colorGrading.mixingSection" />
  <div class="me-mixing" class:is-inert={mixingInert} inert={mixingInert}>
    <AdvancedDisclosure storageKey="colorGrading.mixing">
      {#snippet trigger()}
        <Slider spec={MIXING_MAIN} variant="develop" />
      {/snippet}
      <Slider spec={MIXING_ADVANCED} variant="develop" />
      <div class="me-mixing-ends" aria-hidden="true">
        <span>{t('manualEdit.colorGrading.shadows')}</span>
        <span>{t('manualEdit.colorGrading.highlights')}</span>
      </div>
    </AdvancedDisclosure>
  </div>
  <ColoristSkinGuard />
</div>

<style>
  .me-grading {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    padding: var(--space-2xs) var(--space-sm) var(--space-xs);
  }
  .me-grading-wheel {
    position: relative;
  }
  /* The surface fills a row it is given in Smart. Here it is a square inset in
     a square of the panel's width, which the luminance arc fills: the surface
     draws its rim at 0.46 of its side and the arc expects it at 101/256 of its
     own, so the surface takes 85.9 % and leaves 7.05 % all round. */
  .me-grading-wheel :global(.mood-wheel-box) {
    width: 85.9%;
    height: auto;
    aspect-ratio: 1 / 1;
    margin: 7.05% auto;
  }
  .me-grading-luma {
    position: absolute;
    inset: auto 0 0;
    aspect-ratio: 1 / 1;
    pointer-events: none;
  }
  .me-grading-reset {
    position: absolute;
    right: 0;
    bottom: 0;
    z-index: 1;
  }
  .me-grading-values,
  .me-grading-color {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
  }
  .me-grading-color {
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .me-grading-color.is-locked {
    opacity: 0.35;
  }
  .me-mixing {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .me-mixing.is-inert {
    opacity: 0.35;
  }
  .me-mixing-ends {
    display: flex;
    justify-content: space-between;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
</style>
