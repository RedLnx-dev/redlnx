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
  // Native creative effects share the enabled/identity state contract.
  //
  // An effect can hold its "value when switched on" while `enabled` is false,
  // so each heading carries a state pill (OFF / ON / NO EFFECT from
  // `effectState()`, which mirrors the Rust operators' no-op guards); the pill
  // is also the only off switch. An effect that is off folds to its heading.
  import { reveal } from './lib/motion-transitions.js';
  import Slider from './Slider.svelte';
  import AdvancedDisclosure from './AdvancedDisclosure.svelte';
  import Dropdown from './Dropdown.svelte';
  import Subsection from './Subsection.svelte';
  import StateMark from './atoms/StateMark.svelte';
  import ChromaticControls from './ChromaticControls.svelte';
  import TonalZonesGraph from './TonalZonesGraph.svelte';
  import { ACTIVE, COLORIZE_DEFAULT, effectState, IDLE, OFF, parkedOnLegacy, STATE_LABEL } from './lib/effects-state.js';
  import { sceneLight } from './lib/film-negative.svelte.js';
  import { maskData, maskOwnName, maskType } from './lib/masks.js';
  import { manualEdit, photoEdit } from './lib/store-bridge.js';
  import { t } from './lib/i18n.js';

  let { visible = true } = $props();

  const VIGNETTE_MAIN = { path: 'post_crop_vignette.amount', labelKey: 'manualEdit.effects.vignetteAmount', min: -100, max: 100, step: 1, defaultValue: 0, float: true, enablePath: 'post_crop_vignette.enabled' };
  const VIGNETTE_ADVANCED = [
    { path: 'post_crop_vignette.midpoint', labelKey: 'manualEdit.effects.vignetteMidpoint', min: 0, max: 100, step: 1, defaultValue: 50, float: true },
    { path: 'post_crop_vignette.feather', labelKey: 'manualEdit.effects.vignetteFeather', min: 0, max: 100, step: 1, defaultValue: 50, float: true },
    { path: 'post_crop_vignette.roundness', labelKey: 'manualEdit.effects.vignetteRoundness', min: -100, max: 100, step: 1, defaultValue: 0, float: true },
    { path: 'post_crop_vignette.highlight_contrast', labelKey: 'manualEdit.effects.vignetteHighlightContrast', min: 0, max: 100, step: 1, defaultValue: 0, float: true },
  ];
  const VIGNETTE_STYLE = {
    path: 'post_crop_vignette.style',
    labelKey: 'manualEdit.effects.vignetteStyle',
    options: [
      { value: 'HighlightPriority', labelKey: 'manualEdit.effects.vignetteStyleHP' },
      { value: 'ColorPriority', labelKey: 'manualEdit.effects.vignetteStyleCP' },
      { value: 'PaintOverlay', labelKey: 'manualEdit.effects.vignetteStylePaint' },
    ],
  };

  const GRAIN_MAIN = { path: 'grain.amount', labelKey: 'manualEdit.effects.grainAmount', min: 0, max: 100, step: 1, defaultValue: 25, float: true, enablePath: 'grain.enabled' };
  const GRAIN_ADVANCED = [
    { path: 'grain.size', labelKey: 'manualEdit.effects.grainSize', min: 0, max: 100, step: 1, defaultValue: 25, float: true },
    { path: 'grain.roughness', labelKey: 'manualEdit.effects.grainFrequency', min: 0, max: 100, step: 1, defaultValue: 50, float: true },
  ];
  const GRAIN_TYPE = {
    path: 'grain.film_type',
    labelKey: 'manualEdit.effects.grainType',
    options: [
      { value: 'KodakTriX', labelKey: 'manualEdit.effects.grainTypeTriX' },
      { value: 'KodakPortra', labelKey: 'manualEdit.effects.grainTypePortra' },
      { value: 'IlfordDelta', labelKey: 'manualEdit.effects.grainTypeDelta' },
      { value: 'FujifilmNeopan', labelKey: 'manualEdit.effects.grainTypeNeopan' },
      { value: 'Generic', labelKey: 'manualEdit.effects.grainTypeGeneric' },
      { value: 'Custom', labelKey: 'manualEdit.effects.grainTypeCustom' },
    ],
  };

  const SOFTEN_MAIN = { path: 'soften.mix', labelKey: 'manualEdit.effects.softenMix', min: 0, max: 100, step: 1, defaultValue: 25, float: true, enablePath: 'soften.enabled' };
  const SOFTEN_ADVANCED = [
    { path: 'soften.size', labelKey: 'manualEdit.effects.softenSize', min: 0, max: 100, step: 1, defaultValue: 50, float: true, enablePath: 'soften.enabled' },
    { path: 'soften.saturation', labelKey: 'manualEdit.effects.softenSaturation', min: 0, max: 100, step: 1, defaultValue: 88, float: true, enablePath: 'soften.enabled' },
    { path: 'soften.brightness', labelKey: 'manualEdit.effects.softenBrightness', min: -2, max: 2, step: 0.01, defaultValue: 0.25, float: true, suffix: ' EV', enablePath: 'soften.enabled' },
  ];

  const BLOOM_MAIN = { path: 'bloom.strength', labelKey: 'manualEdit.effects.bloomStrength', min: 0, max: 100, step: 1, defaultValue: 15, float: true, enablePath: 'bloom.enabled' };
  const BLOOM_ADVANCED = [
    { path: 'bloom.threshold', labelKey: 'manualEdit.effects.bloomThreshold', min: 0, max: 100, step: 1, defaultValue: 75, float: true, enablePath: 'bloom.enabled' },
    { path: 'bloom.size', labelKey: 'manualEdit.effects.bloomSize', min: 0, max: 100, step: 1, defaultValue: 12, float: true, enablePath: 'bloom.enabled' },
  ];

  const HALATION_MAIN = { path: 'halation.strength', labelKey: 'manualEdit.effects.halationStrength', min: 0, max: 100, step: 1, defaultValue: 15, float: true, enablePath: 'halation.enabled' };
  const HALATION_ADVANCED = [
    { path: 'halation.threshold', labelKey: 'manualEdit.effects.halationThreshold', min: 0, max: 100, step: 1, defaultValue: 88, float: true, enablePath: 'halation.enabled' },
    { path: 'halation.size', labelKey: 'manualEdit.effects.halationSize', min: 0, max: 100, step: 1, defaultValue: 18, float: true, enablePath: 'halation.enabled' },
    { path: 'halation.warmth', labelKey: 'manualEdit.effects.halationWarmth', min: 0, max: 100, step: 1, defaultValue: 100, float: true, enablePath: 'halation.enabled' },
  ];

  const ANAMORPHIC_MAIN = { path: 'anamorphic.strength', labelKey: 'manualEdit.effects.bloomStrength', min: 0, max: 100, step: 1, defaultValue: 40, float: true, enablePath: 'anamorphic.enabled' };
  const ANAMORPHIC_ADVANCED = [
    { path: 'anamorphic.streak', labelKey: 'manualEdit.effects.anamorphicStreak', min: 0, max: 100, step: 1, defaultValue: 50, float: true },
    { path: 'anamorphic.warmth', labelKey: 'manualEdit.effects.halationWarmth', min: -100, max: 100, step: 1, defaultValue: -40, float: true },
    { path: 'anamorphic.threshold', labelKey: 'manualEdit.effects.bloomThreshold', min: 0, max: 100, step: 1, defaultValue: 85, float: true },
    { path: 'anamorphic.size', labelKey: 'manualEdit.effects.bloomSize', min: 0, max: 100, step: 1, defaultValue: 20, float: true },
  ];

  const PRO_MIST_MAIN = { path: 'pro_mist.strength', labelKey: 'manualEdit.effects.bloomStrength', min: 0, max: 100, step: 1, defaultValue: 20, float: true, enablePath: 'pro_mist.enabled' };
  const PRO_MIST_ADVANCED = [
    { path: 'pro_mist.threshold', labelKey: 'manualEdit.effects.bloomThreshold', min: 0, max: 100, step: 1, defaultValue: 62, float: true },
    { path: 'pro_mist.size', labelKey: 'manualEdit.effects.diffusionSize', min: 0, max: 100, step: 1, defaultValue: 64, float: true },
    { path: 'pro_mist.veil', labelKey: 'manualEdit.effects.mistVeil', min: 0, max: 100, step: 1, defaultValue: 50, float: true },
    { path: 'pro_mist.blacks', labelKey: 'manualEdit.effects.mistBlacks', min: 0, max: 100, step: 1, defaultValue: 40, float: true },
    { path: 'pro_mist.softness', labelKey: 'manualEdit.effects.mistSoftness', min: 0, max: 100, step: 1, defaultValue: 50, float: true },
    { path: 'pro_mist.color', labelKey: 'manualEdit.effects.mistColor', min: 0, max: 100, step: 1, defaultValue: 100, float: true },
  ];
  const DARK_ORTON_MAIN = { path: 'dark_orton.strength', labelKey: 'manualEdit.effects.bloomStrength', min: 0, max: 100, step: 1, defaultValue: 25, float: true, enablePath: 'dark_orton.enabled' };
  const DARK_ORTON_ADVANCED = [
    { path: 'dark_orton.size', labelKey: 'manualEdit.effects.diffusionSize', min: 0, max: 100, step: 1, defaultValue: 40, float: true },
    { path: 'dark_orton.density', labelKey: 'manualEdit.effects.ortonDensity', min: 0, max: 100, step: 1, defaultValue: 0, float: true },
    { path: 'dark_orton.highlights', labelKey: 'manualEdit.effects.ortonHighlights', min: 0, max: 100, step: 1, defaultValue: 80, float: true },
    { path: 'dark_orton.saturation', labelKey: 'manualEdit.effects.softenSaturation', min: 0, max: 100, step: 1, defaultValue: 100, float: true },
  ];
  const CRISP_MAIN = { path: 'crisp.strength', labelKey: 'manualEdit.effects.bloomStrength', min: 0, max: 100, step: 1, defaultValue: 50, float: true, enablePath: 'crisp.enabled' };
  const CRISP_ADVANCED = [
    { path: 'crisp.size', labelKey: 'manualEdit.effects.diffusionSize', min: 0, max: 100, step: 1, defaultValue: 40, float: true },
    { path: 'crisp.detail', labelKey: 'manualEdit.effects.crispDetail', min: 0, max: 100, step: 1, defaultValue: 60, float: true },
    { path: 'crisp.contrast', labelKey: 'manualEdit.effects.crispContrast', min: 0, max: 100, step: 1, defaultValue: 60, float: true },
  ];
  const LIGHT_WRAP_MAIN = { path: 'light_wrap.strength', labelKey: 'manualEdit.effects.bloomStrength', min: 0, max: 100, step: 1, defaultValue: 40, float: true, enablePath: 'light_wrap.enabled' };
  const LIGHT_WRAP_ADVANCED = [
    { path: 'light_wrap.size', labelKey: 'manualEdit.effects.wrapSize', min: 0, max: 100, step: 1, defaultValue: 70, float: true },
  ];
  const BLEACH_MAIN = { path: 'bleach_bypass.strength', labelKey: 'manualEdit.effects.bloomStrength', min: 0, max: 100, step: 1, defaultValue: 50, float: true, enablePath: 'bleach_bypass.enabled' };
  const BLEACH_ADVANCED = [];
  const COLORIZE_MAIN = { path: 'colorize.hue', labelKey: 'manualEdit.effects.colorizeHue', min: 0, max: 360, step: 1, defaultValue: COLORIZE_DEFAULT.hue, float: true, suffix: '°', enablePath: 'colorize.enabled' };
  const COLORIZE_ADVANCED = [
    { path: 'colorize.saturation', labelKey: 'manualEdit.effects.softenSaturation', min: 0, max: 100, step: 1, defaultValue: COLORIZE_DEFAULT.saturation, float: true, enablePath: 'colorize.enabled' },
    { path: 'colorize.strength', labelKey: 'manualEdit.effects.bloomStrength', min: 0, max: 100, step: 1, defaultValue: COLORIZE_DEFAULT.strength, float: true, enablePath: 'colorize.enabled' },
  ];
  const SPLIT_MAIN = { path: 'split_toning.strength', labelKey: 'manualEdit.effects.bloomStrength', min: 0, max: 100, step: 1, defaultValue: 30, float: true, enablePath: 'split_toning.enabled' };
  const SPLIT_ADVANCED = [
    { path: 'split_toning.highlights_hue', labelKey: 'manualEdit.effects.toningHighlightsHue', min: 0, max: 360, step: 1, defaultValue: 45, float: true, suffix: '°', enablePath: 'split_toning.enabled' },
    { path: 'split_toning.highlights_saturation', labelKey: 'manualEdit.effects.toningHighlightsSaturation', min: 0, max: 100, step: 1, defaultValue: 50, float: true, enablePath: 'split_toning.enabled' },
    { path: 'split_toning.shadows_hue', labelKey: 'manualEdit.effects.toningShadowsHue', min: 0, max: 360, step: 1, defaultValue: 225, float: true, suffix: '°', enablePath: 'split_toning.enabled' },
    { path: 'split_toning.shadows_saturation', labelKey: 'manualEdit.effects.toningShadowsSaturation', min: 0, max: 100, step: 1, defaultValue: 50, float: true, enablePath: 'split_toning.enabled' },
    { path: 'split_toning.balance', labelKey: 'manualEdit.effects.toningBalance', min: -100, max: 100, step: 1, defaultValue: 0, float: true, enablePath: 'split_toning.enabled' },
  ];

  const SECTIONS = [
    { key: 'bloom', group: 'optics', labelKey: 'manualEdit.effects.bloomSection', storageKey: 'effects.bloom', main: BLOOM_MAIN, advanced: BLOOM_ADVANCED },
    { key: 'halation', group: 'optics', labelKey: 'manualEdit.effects.halationSection', storageKey: 'effects.halation', main: HALATION_MAIN, advanced: HALATION_ADVANCED },
    { key: 'pro_mist', group: 'optics', labelKey: 'manualEdit.effects.pro_mistSection', storageKey: 'effects.pro_mist', main: PRO_MIST_MAIN, advanced: PRO_MIST_ADVANCED },
    { key: 'anamorphic', group: 'optics', labelKey: 'manualEdit.effects.anamorphicSection', storageKey: 'effects.anamorphic', main: ANAMORPHIC_MAIN, advanced: ANAMORPHIC_ADVANCED },
    { key: 'soften', group: 'optics', labelKey: 'manualEdit.effects.softenSection', storageKey: 'effects.soften', main: SOFTEN_MAIN, advanced: SOFTEN_ADVANCED },
    { key: 'dark_orton', group: 'optics', labelKey: 'manualEdit.effects.dark_ortonSection', storageKey: 'effects.dark_orton', main: DARK_ORTON_MAIN, advanced: DARK_ORTON_ADVANCED },
    { key: 'crisp', group: 'optics', labelKey: 'manualEdit.effects.crispSection', storageKey: 'effects.crisp', main: CRISP_MAIN, advanced: CRISP_ADVANCED },
    { key: 'light_wrap', group: 'optics', labelKey: 'manualEdit.effects.light_wrapSection', storageKey: 'effects.light_wrap', main: LIGHT_WRAP_MAIN, advanced: LIGHT_WRAP_ADVANCED },
    { key: 'grain', group: 'film', labelKey: 'manualEdit.effects.grainSection', storageKey: 'effects.grain', main: GRAIN_MAIN, advanced: GRAIN_ADVANCED, dropdown: GRAIN_TYPE },
    { key: 'post_crop_vignette', group: 'film', labelKey: 'manualEdit.effects.vignetteSection', storageKey: 'effects.vignette', main: VIGNETTE_MAIN, advanced: VIGNETTE_ADVANCED, dropdown: VIGNETTE_STYLE },
    { key: 'bleach_bypass', group: 'film', labelKey: 'manualEdit.effects.bleach_bypassSection', storageKey: 'effects.bleach_bypass', main: BLEACH_MAIN, advanced: BLEACH_ADVANCED },
    { key: 'split_toning', group: 'color', labelKey: 'manualEdit.effects.split_toningSection', storageKey: 'effects.split_toning', main: SPLIT_MAIN, advanced: SPLIT_ADVANCED },
    { key: 'colorize', group: 'color', labelKey: 'manualEdit.effects.colorizeSection', storageKey: 'effects.colorize', main: COLORIZE_MAIN, advanced: COLORIZE_ADVANCED },
  ];

  const GROUPS = [
    { id: 'optics', labelKey: 'manualEdit.effects.groupOptics' },
    { id: 'film', labelKey: 'manualEdit.effects.groupFilm' },
    { id: 'color', labelKey: 'manualEdit.effects.groupColor', hasZones: true },
  ];


  const adjustments = $derived(photoEdit.adjustments);
  const wrapMaskSpec = $derived({
    path: 'light_wrap.mask_id',
    labelKey: 'manualEdit.effects.wrapMask',
    options: [
      { value: '', labelKey: 'manualEdit.effects.wrapSelectMask' },
      ...(adjustments?.masks ?? []).map((mask) => ({ value: maskData(mask).id, label: maskOwnName(mask) || maskType(mask) })),
    ],
  });
  const states = $derived(
    Object.fromEntries(SECTIONS.map(({ key }) => [key, effectState(adjustments, key)])),
  );

  // Tonal zones have no switch: the set is off while empty, and a zone that
  // adds no chroma does nothing.
  const zonesState = $derived.by(() => {
    const zones = adjustments?.tonal_zones?.zones ?? [];
    if (!zones.length) return OFF;
    return zones.some((zone) => Number(zone.chroma) !== 0) ? ACTIVE : IDLE;
  });

  let zonesOpen = $state(false);
  let lastZonesPhoto = null;
  $effect(() => {
    const path = photoEdit.photoPath ?? null;
    if (path === lastZonesPhoto) return;
    lastZonesPhoto = path;
    zonesOpen = zonesState !== OFF;
  });

  // Light wrap needs a mask to do anything: it shows only on a photo that
  // carries it, where it can be switched off.
  const rows = $derived(
    SECTIONS.filter(({ key }) => key !== 'light_wrap' || states.light_wrap !== OFF),
  );
  const grouped = $derived(
    GROUPS.map((group) => {
      const items = rows.filter((section) => section.group === group.id);
      const active = items.filter((section) => states[section.key] !== OFF);
      return { ...group, items, active };
    }),
  );

  function toggleEffect(key) {
    const on = states[key] === OFF;
    const entries = [[`${key}.enabled`, on]];
    if (on && parkedOnLegacy(adjustments, key)) {
      const { main, advanced } = SECTIONS.find((section) => section.key === key);
      for (const spec of [main, ...advanced]) entries.push([spec.path, spec.defaultValue]);
    }
    manualEdit.setAdjustmentsPaths(entries, `${key}.enabled`);
  }
</script>

<!-- One small glyph per effect gives each its own face in a list of look-alike
     sliders. -->
{#snippet glyph(key)}
  <svg class="me-effect-glyph" viewBox="0 0 16 16" aria-hidden="true">
    {#if key === 'post_crop_vignette'}
      <rect x="1.8" y="3" width="12.4" height="10" rx="1.2" />
      <path d="M1.8 6.2A3.2 3.2 0 0 0 5 3M14.2 6.2A3.2 3.2 0 0 1 11 3M1.8 9.8A3.2 3.2 0 0 1 5 13M14.2 9.8A3.2 3.2 0 0 0 11 13" class="soft" />
    {:else if key === 'grain'}
      <rect x="2.2" y="2.2" width="11.6" height="11.6" rx="1" class="soft" />
      {#each [[5.2, 5.2], [9.5, 4.8], [11.2, 7.6], [6.4, 8.6], [9.2, 10.6], [5.0, 11.2]] as [x, y] (`${x}-${y}`)}
        <circle cx={x} cy={y} r="0.85" class="dot" />
      {/each}
    {:else if key === 'bloom'}
      <circle cx="8" cy="8" r="2.1" />
      <path d="M8 1.6v2.3M8 12.1v2.3M1.6 8h2.3M12.1 8h2.3M3.5 3.5l1.5 1.5M11 11l1.5 1.5M3.5 12.5 5 11M11 5l1.5-1.5" />
    {:else if key === 'halation'}
      <circle cx="8" cy="8" r="2.1" class="dot" />
      <circle cx="8" cy="8" r="4.3" />
      <circle cx="8" cy="8" r="6.3" class="soft" />
    {:else if key === 'pro_mist'}
      <circle cx="8" cy="6.2" r="2.5" />
      <path d="M2.2 10.2h11.6M3.6 12.5h8.8M5.4 14.6h5.2" class="soft" />
    {:else if key === 'anamorphic'}
      <ellipse cx="8" cy="8" rx="3.4" ry="1.6" />
      <path d="M1.2 8h13.6" />
      <circle cx="8" cy="8" r="0.9" class="dot" />
    {:else if key === 'soften'}
      <circle cx="6.4" cy="8" r="3.8" />
      <circle cx="9.6" cy="8" r="3.8" class="soft" />
    {:else if key === 'dark_orton'}
      <circle cx="8" cy="8" r="5.6" class="soft" />
      <path d="M9.7 4.4a4.1 4.1 0 1 0 0 7.2 3.2 3.2 0 1 1 0-7.2Z" class="dot" />
    {:else if key === 'crisp'}
      <path d="M8 1.8 13.8 8 8 14.2 2.2 8Z" />
      <path d="M8 5 10.8 8 8 11 5.2 8Z" class="dot" />
    {:else if key === 'light_wrap'}
      <rect x="4.5" y="4.5" width="7" height="7" rx="1" />
      <path d="M2.2 6.5V4a1.8 1.8 0 0 1 1.8-1.8h2.5M13.8 9.5V12a1.8 1.8 0 0 1-1.8 1.8H9.5" class="soft" />
    {:else if key === 'bleach_bypass'}
      <rect x="2.2" y="2.2" width="11.6" height="11.6" rx="1" />
      <path d="M2.2 13.8 13.8 2.2v11.6Z" class="dot" />
    {:else if key === 'colorize'}
      <path d="M8 2.2C5.8 5.4 3.5 7.7 3.5 10.2a4.5 4.5 0 0 0 9 0C12.5 7.7 10.2 5.4 8 2.2Z" />
      <path d="M6.2 10.4a2 2 0 0 0 2 1.8" />
    {:else if key === 'split_toning'}
      <circle cx="8" cy="8" r="5.6" />
      <path d="M8 2.4a5.6 5.6 0 0 1 0 11.2z" class="dot" />
    {:else}
      <path d="M1.8 12.5h12.4" />
      <path d="M2.5 12.5c2.6 0 2.9-8 5.5-8s2.9 8 5.5 8" />
    {/if}
  </svg>
{/snippet}

<div class="me-effects">
  {#each grouped as group (group.id)}
    <div class="me-effects-group">
      <div class="me-effects-group-head">{t(group.labelKey)}</div>
      <div class="me-effects-grid">
        {#each group.items as section (section.key)}
          {@const state = states[section.key]}
          <button
            type="button"
            class="me-effect-tile"
            class:is-active={state === ACTIVE}
            class:is-idle={state === IDLE}
            aria-pressed={state !== OFF}
            aria-label={`${t(section.labelKey)} — ${t(STATE_LABEL[state])}`}
            onclick={() => toggleEffect(section.key)}
          >
            {@render glyph(section.key)}
            <span class="me-effect-tile-label">{t(section.labelKey)}</span>
            <span class="me-effect-tile-dot" aria-hidden="true"></span>
          </button>
        {/each}
        {#if group.hasZones}
          <button
            type="button"
            class="me-effect-tile"
            class:is-active={zonesState === ACTIVE}
            class:is-idle={zonesState === IDLE || (zonesOpen && zonesState === OFF)}
            aria-pressed={zonesOpen}
            aria-label={`${t('manualEdit.basic.tonalZones.title')} — ${t(STATE_LABEL[zonesState])}`}
            onclick={() => (zonesOpen = !zonesOpen)}
          >
            {@render glyph('tonal_zones')}
            <span class="me-effect-tile-label">{t('manualEdit.basic.tonalZones.title')}</span>
            <span class="me-effect-tile-dot" aria-hidden="true"></span>
          </button>
        {/if}
      </div>

      {#if group.active.length || (group.hasZones && zonesOpen)}
        <div class="me-effect-cards">
          {#each group.active as section (section.key)}
            <div class="me-effect-card" transition:reveal>
              <div class="me-effect-card-head">
                <Subsection labelKey={section.labelKey}>
                  {#snippet leading()}{@render glyph(section.key)}{/snippet}
                  {#snippet trailing()}
                    <button
                      type="button"
                      class="me-effect-switch"
                      aria-pressed="true"
                      aria-label={`${t(section.labelKey)} — ${t(STATE_LABEL[states[section.key]])}`}
                      onclick={() => toggleEffect(section.key)}
                    >
                      <StateMark state={states[section.key]}>{t(STATE_LABEL[states[section.key]])}</StateMark>
                    </button>
                  {/snippet}
                </Subsection>
              </div>
              <div class="me-effect-card-controls" class:has-advanced={section.advanced.length > 0}>
                {#if section.key === 'light_wrap'}
                  <Dropdown spec={wrapMaskSpec} />
                {/if}
                {#if section.advanced.length === 0}
                  <Slider spec={section.main} variant="develop" />
                {:else}
                  <AdvancedDisclosure storageKey={section.storageKey}>
                    {#snippet trigger()}
                      <Slider spec={section.main} variant="develop" />
                    {/snippet}
                    <div class="me-effect-advanced">
                      {#each section.advanced as spec (spec.path)}
                        <Slider {spec} variant="develop" />
                      {/each}
                      {#if section.dropdown}
                        <Dropdown spec={section.dropdown} />
                      {/if}
                    </div>
                  </AdvancedDisclosure>
                {/if}
              </div>
            </div>
          {/each}

          {#if group.hasZones && zonesOpen}
            <div class="me-effect-card" transition:reveal>
              <div class="me-effect-card-head">
                <Subsection labelKey="manualEdit.basic.tonalZones.title">
                  {#snippet leading()}{@render glyph('tonal_zones')}{/snippet}
                  {#snippet trailing()}
                    <StateMark state={zonesState}>{t(STATE_LABEL[zonesState])}</StateMark>
                  {/snippet}
                </Subsection>
              </div>
              <div class="me-effect-card-controls">
                {#if !sceneLight(photoEdit)}
                  <span class="me-effect-raw-only">{t('manualEdit.rawOnly')}</span>
                {:else}
                  <ChromaticControls>
                    <TonalZonesGraph {visible} />
                  </ChromaticControls>
                {/if}
              </div>
            </div>
          {/if}
        </div>
      {/if}
    </div>
  {/each}
</div>

<style>
  .me-effects {
    display: flex;
    flex-direction: column;
    gap: var(--space-md);
    padding: var(--space-2xs) var(--space-sm) var(--space-xs);
  }
  .me-effects-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
  }
  .me-effects-group-head {
    color: var(--text-muted);
    font: 600 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .me-effects-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2xs);
  }
  .me-effect-tile {
    --tile-burn: 0%;
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    min-width: 0;
    padding: var(--space-xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: linear-gradient(
      115deg,
      var(--bg-input) 50%,
      color-mix(in srgb, var(--primary) var(--tile-burn), var(--bg-input))
    );
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.25 var(--mono);
    text-align: left;
    cursor: pointer;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover);
  }
  .me-effect-tile:hover {
    border-color: var(--border-light);
    color: var(--text-bright);
  }
  .me-effect-tile.is-idle {
    border-color: var(--border-light);
    color: var(--text);
  }
  .me-effect-tile.is-active {
    --tile-burn: 18%;
    border-color: var(--primary-border);
    color: var(--text-bright);
  }
  .me-effect-tile:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .me-effect-tile-label {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .me-effect-tile-dot {
    flex: none;
    width: var(--space-2xs);
    height: var(--space-2xs);
    border-radius: 50%;
    background: var(--border-light);
    opacity: 0.45;
  }
  .me-effect-tile.is-idle .me-effect-tile-dot {
    background: var(--text-muted);
    opacity: 0.9;
  }
  .me-effect-tile.is-active .me-effect-tile-dot {
    background: var(--primary);
    opacity: 1;
  }
  .me-effect-cards {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
  }
  .me-effect-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    padding: var(--space-xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }
  .me-effect-card-head {
    padding-bottom: var(--space-2xs);
    border-bottom: 1px solid var(--border);
  }
  .me-effect-card-head :global(.me-subsection) {
    margin: 0;
  }
  .me-effect-card-controls {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
  }
  /* Reserve the disclosure chevron gutter inside the bordered card so the arrow
     aligns cleanly with the heading icon instead of touching the left border. */
  .me-effect-card-controls.has-advanced {
    padding-left: var(--space-md);
  }
  .me-effect-card-controls :global(.me-disclosure-body) {
    margin-left: 0;
    --me-label-indent: 0px;
  }
  .me-effect-switch {
    flex: 0 0 auto;
    padding: 0;
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    cursor: pointer;
  }
  .me-effect-switch:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .me-effect-raw-only {
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.25 var(--mono);
  }
  .me-effect-advanced {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding-top: var(--space-3xs);
  }
  .me-effect-glyph {
    flex: none;
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .me-effect-tile.is-active .me-effect-glyph {
    color: var(--primary);
  }
  .me-effect-glyph .soft {
    stroke-dasharray: 1.5 1.5;
    opacity: 0.7;
  }
  .me-effect-glyph .dot {
    fill: currentColor;
    stroke: none;
  }
</style>
