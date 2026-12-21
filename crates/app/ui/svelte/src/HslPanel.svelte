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
  import TabStrip from './TabStrip.svelte';
  import ColorSwatch from './atoms/ColorSwatch.svelte';
  import ColoristSkinGuard from './molecules/ColoristSkinGuard.svelte';
  import PillSwitch from './molecules/PillSwitch.svelte';
  import ColoristWheel from './ColoristWheel.svelte';
  import { manualEdit, selectReadable } from './lib/store-bridge.js';
  import {
    COLOR_SWATCHES,
    COLORIST_DEPTH,
    COLORIST_GROUPS,
    COLORIST_KEYS,
    COLORIST_PURITY,
    coloristHasMoves,
    colourSetAtDefault as atDefault,
    commitIn,
    readAt,
  } from './lib/colorist-specs.js';
  import { switchColourMode } from '../../features/manual-edit/api.js';
  import { showToast } from '../../shared/toast.js';
  import { GLIDE } from './lib/glide-meta.js';
  import { t } from './lib/i18n.js';

  const COLORS = Object.keys(COLOR_SWATCHES);
  const DIMS = ['hue', 'saturation', 'luminance'];
  const TAB_KEYS = [...DIMS, 'all'];
  const STORAGE_KEY = 'redlnx.manualEdit.hsl.tab';

  // The tabs and the mode last picked, kept across sessions.
  function remembered(key, options, fallback) {
    try {
      const stored = localStorage.getItem(key);
      return options.includes(stored) ? stored : fallback;
    } catch (_) {
      return fallback;
    }
  }

  function remember(key, value) {
    try {
      localStorage.setItem(key, value);
    } catch (_) {
      return;
    }
  }

  const buildSpec = (color, dim, labelKey, swatchColor) => ({
    path: `hsl.${color}.${dim}`,
    commit: commitIn('Classic', `hsl.${color}.${dim}`),
    labelKey,
    min: -100,
    max: 100,
    step: 1,
    defaultValue: 0,
    swatchColor,
    rangeRamp: `var(--hsl-track-${dim}-${color})`,
  });

  const specsFor = (dim) =>
    COLORS.map((color) => buildSpec(color, dim, `manualEdit.hsl.color.${color}`, COLOR_SWATCHES[color]));

  const specsForColor = (color) =>
    DIMS.map((dim) => buildSpec(color, dim, `manualEdit.hsl.tab.${dim}`, undefined));

  let activeDim = $state(remembered(STORAGE_KEY, TAB_KEYS, 'hue'));
  const dimTabs = $derived(TAB_KEYS.map((dim) => ({ key: dim, label: t(`manualEdit.hsl.tab.${dim}`) })));

  function selectDim(key) {
    activeDim = key;
    remember(STORAGE_KEY, key);
  }

  // Perceptual: eight bands every 45 degrees of hue, in degrees and percent,
  // each shown with the nearest Classic swatch.
  const BANDS = [
    ['red', 'red'],
    ['orange', 'orange'],
    ['yellow', 'yellow'],
    ['green', 'green'],
    ['cyan', 'aqua'],
    ['blue', 'blue'],
    ['lavender', 'purple'],
    ['magenta', 'magenta'],
  ];
  const PERCEPTUAL_DIMS = {
    hue: { min: -180, suffix: '°' },
    saturation: { min: -100, suffix: '%', ramp: 'saturation' },
    brightness: { min: -100, suffix: '%', ramp: 'luminance' },
  };
  const PERCEPTUAL_DIM_KEYS = Object.keys(PERCEPTUAL_DIMS);
  const PERCEPTUAL_TAB_KEYS = [...PERCEPTUAL_DIM_KEYS, 'all'];
  const PERCEPTUAL_STORAGE_KEY = 'redlnx.manualEdit.hslPerceptual.tab';

  const perceptualSpec = (band, swatch, dim, labelKey, swatchColor) => {
    const path = `hsl_perceptual.${band}.${dim}`;
    const { min, suffix, ramp } = PERCEPTUAL_DIMS[dim];
    return {
      path,
      read: readAt(path, 0),
      commit: commitIn('Perceptual', path),
      labelKey,
      min,
      max: -min,
      step: 0.1,
      defaultValue: 0,
      float: true,
      suffix,
      swatchColor,
      rangeRamp: ramp && `var(--hsl-track-${ramp}-${swatch})`,
    };
  };

  const perceptualSpecsFor = (dim) =>
    BANDS.map(([band, swatch]) =>
      perceptualSpec(band, swatch, dim, `manualEdit.hsl.color.${band}`, COLOR_SWATCHES[swatch]),
    );

  const perceptualSpecsForBand = (band, swatch) =>
    PERCEPTUAL_DIM_KEYS.map((dim) => perceptualSpec(band, swatch, dim, `manualEdit.hsl.tab.${dim}`, undefined));

  let perceptualDim = $state(remembered(PERCEPTUAL_STORAGE_KEY, PERCEPTUAL_TAB_KEYS, 'hue'));
  const perceptualTabs = $derived(
    PERCEPTUAL_TAB_KEYS.map((dim) => ({ key: dim, label: t(`manualEdit.hsl.tab.${dim}`) })),
  );

  function selectPerceptualDim(key) {
    perceptualDim = key;
    remember(PERCEPTUAL_STORAGE_KEY, key);
  }

  let coloristFocus = $state(-1);
  const leaveColour = (index) => {
    if (coloristFocus === index) coloristFocus = -1;
  };

  // The mode picks the panel. A photo with no colour edit shows the mode last
  // picked, and picking one there changes only the panel; a photo with a
  // colour edit shows its own, and a switch carries the edit into the new
  // mode's controls as one history step; an edit made while it runs wins.
  const MODES = ['Classic', 'Perceptual', 'Colorist'];
  const MODE_STORAGE_KEY = 'redlnx.manualEdit.hsl.mode';
  const PRIMARIES = ['red_hue', 'red_saturation', 'green_hue', 'green_saturation', 'blue_hue', 'blue_saturation'];
  // The sets a colour mode shows, Calibration's primaries among them.
  const carriesColour = (adjustments) =>
    !atDefault(adjustments?.hsl) ||
    !atDefault(adjustments?.hsl_perceptual) ||
    coloristHasMoves(adjustments?.colorist) ||
    PRIMARIES.some((key) => adjustments?.calibration?.[key]);
  let lastMode = $state(remembered(MODE_STORAGE_KEY, MODES, 'Classic'));
  const photoMode = selectReadable(
    (state) => ({
      mode: state?.adjustments?.colour_mode ?? 'Classic',
      edited: carriesColour(state?.adjustments),
    }),
    (a, b) => a.mode === b.mode && a.edited === b.edited,
  );
  const shownMode = $derived($photoMode.edited ? $photoMode.mode : lastMode);
  const modeOptions = $derived(
    MODES.map((id) => ({ id, label: t(`manualEdit.colorMode.${id.toLowerCase()}`) })),
  );
  let switching = false;

  async function chooseMode(target) {
    const before = manualEdit.getState();
    if (switching || !before.adjustments || before.loading || target === shownMode) return;
    lastMode = target;
    remember(MODE_STORAGE_KEY, target);
    if (!carriesColour(before.adjustments)) return;
    switching = true;
    try {
      const develop = await switchColourMode(target, before);
      const now = manualEdit.getState();
      if (now.photoPath !== before.photoPath || now.adjustments !== before.adjustments) return;
      manualEdit.setAdjustments(develop, GLIDE, manualEdit.ADJUSTMENTS_FROM_USER, 'colour_mode');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      switching = false;
    }
  }
</script>

<div class="me-hsl">
  <div class="me-hsl-mode">
    <PillSwitch options={modeOptions} value={shownMode} onchange={chooseMode} label={t('manualEdit.colorMode.label')} />
  </div>

  {#if shownMode === 'Perceptual'}
    <TabStrip tabs={perceptualTabs} active={perceptualDim} onselect={selectPerceptualDim} />

    {#each PERCEPTUAL_DIM_KEYS as dim (dim)}
      <div class="me-tab-panel" class:hidden={perceptualDim !== dim}>
        {#if dim === 'brightness'}
          {#each perceptualSpecsFor(dim) as spec (spec.path)}<Slider {spec} variant="develop" />{/each}
        {:else}
          <ChromaticControls>
            {#each perceptualSpecsFor(dim) as spec (spec.path)}<Slider {spec} variant="develop" />{/each}
          </ChromaticControls>
        {/if}
      </div>
    {/each}

    <div class="me-tab-panel" class:hidden={perceptualDim !== 'all'}>
      {#each BANDS as [band, swatch] (band)}
        <div class="me-hsl-group">
          <div class="me-hsl-group-head">
            <ColorSwatch color={COLOR_SWATCHES[swatch]} />
            <span>{t(`manualEdit.hsl.color.${band}`)}</span>
          </div>
          {#each perceptualSpecsForBand(band, swatch) as spec (spec.path)}
            {#if spec.path.endsWith('.brightness')}
              <Slider {spec} variant="develop" />
            {:else}
              <ChromaticControls><Slider {spec} variant="develop" /></ChromaticControls>
            {/if}
          {/each}
        </div>
      {/each}
    </div>
  {:else if shownMode === 'Colorist'}
    <div class="me-tab-panel me-colorist-panel">
      <div class="me-colorist-sticky">
        <div class="me-colorist-wheel-slot">
          <ColoristWheel colours={COLORIST_KEYS} focus={coloristFocus} />
        </div>
        <div class="me-colorist-global">
          <div class="me-hsl-group-head">
            <span>{t('manualEdit.colorGrading.global')}</span>
          </div>
          <ChromaticControls><Slider spec={COLORIST_PURITY} variant="develop" /></ChromaticControls>
          <ColoristSkinGuard />
          <Slider spec={COLORIST_DEPTH} variant="develop" />
        </div>
      </div>
      <div class="me-colorist-rows">
        {#each COLORIST_GROUPS as group, index (group.key)}
          <div
            class="me-hsl-group"
            role="group"
            aria-label={t(`manualEdit.hsl.color.${group.key}`)}
            onpointerenter={() => (coloristFocus = index)}
            onpointerleave={() => leaveColour(index)}
            onfocusin={() => (coloristFocus = index)}
            onfocusout={() => leaveColour(index)}
          >
            <div class="me-hsl-group-head">
              <ColorSwatch color={group.swatch} />
              <span>{t(`manualEdit.hsl.color.${group.key}`)}</span>
            </div>
            {#each group.specs as spec (spec.path)}
              {#if spec.chromatic}
                <ChromaticControls><Slider {spec} variant="develop" /></ChromaticControls>
              {:else}
                <Slider {spec} variant="develop" />
              {/if}
            {/each}
          </div>
        {/each}
      </div>
    </div>
  {:else}
    <TabStrip tabs={dimTabs} active={activeDim} onselect={selectDim} />

    {#each DIMS as dim (dim)}
      <div class="me-tab-panel" class:hidden={activeDim !== dim}>
        {#if dim === 'luminance'}
          {#each specsFor(dim) as spec (spec.path)}<Slider {spec} variant="develop" />{/each}
        {:else}
          <ChromaticControls>
            {#each specsFor(dim) as spec (spec.path)}<Slider {spec} variant="develop" />{/each}
          </ChromaticControls>
        {/if}
      </div>
    {/each}

    <div class="me-tab-panel" class:hidden={activeDim !== 'all'}>
      {#each COLORS as color (color)}
        <div class="me-hsl-group">
          <div class="me-hsl-group-head">
            <ColorSwatch color={COLOR_SWATCHES[color]} />
            <span>{t(`manualEdit.hsl.color.${color}`)}</span>
          </div>
          {#each specsForColor(color) as spec (spec.path)}
            {#if spec.path.endsWith('.luminance')}
              <Slider {spec} variant="develop" />
            {:else}
              <ChromaticControls><Slider {spec} variant="develop" /></ChromaticControls>
            {/if}
          {/each}
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .me-hsl {
    /* Depth takes light from dense colours: a neutral ramp into the dark. */
    --colorist-depth-track: linear-gradient(
      to right,
      var(--slider-swatch-neutral),
      color-mix(in srgb, var(--slider-swatch-neutral) 25%, var(--hsl-luminance-shadow))
    );
    container-type: inline-size;
    container-name: hsl-panel;
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-2xs) var(--space-sm) var(--space-xs);
  }
  /* Every value takes one box whatever its unit, sign or weight, so a row
     keeps its place from tab to tab and mode to mode. */
  .me-hsl :global(.me-slider) {
    --me-value-w: auto;
  }
  .me-hsl :global(:is(.me-slider-value, .me-slider-value-input)) {
    width: 7ch;
  }
  .me-hsl :global(.me-slider-value) {
    height: calc(1em + 2 * var(--me-value-hit));
  }
  /* A wrapped list keeps the pitch of an unwrapped one. */
  .me-tab-panel > :global(.chromatic-controls) {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
  }
  /* Pinned wheel header so the six bands scroll underneath in the rail itself.
     Under 440px only the wheel sticks while Global sliders keep full width;
     above 440px there is room to pair wheel and Global side by side cleanly. */
  .me-colorist-sticky {
    display: contents;
  }
  .me-colorist-wheel-slot {
    position: sticky;
    top: 0;
    z-index: 3;
    padding: var(--space-2xs) 0 var(--space-xs);
    background: var(--section-bg, var(--bg-elevated));
    border-bottom: 1px solid var(--border);
    min-width: 0;
  }
  .me-colorist-wheel-slot :global(.colorist-wheel) {
    max-width: 12.5rem;
  }
  .me-colorist-global {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding-top: var(--space-2xs);
    min-width: 0;
  }
  @container hsl-panel (min-width: 440px) {
    .me-colorist-sticky {
      position: sticky;
      top: 0;
      z-index: 3;
      display: grid;
      grid-template-columns: minmax(9.5rem, 38%) minmax(0, 1fr);
      align-items: center;
      gap: var(--space-sm);
      padding: var(--space-2xs) 0 var(--space-xs);
      background: var(--section-bg, var(--bg-elevated));
      border-bottom: 1px solid var(--border);
    }
    .me-colorist-wheel-slot {
      position: static;
      padding: 0;
      background: transparent;
      border-bottom: 0;
    }
    .me-colorist-wheel-slot :global(.colorist-wheel) {
      max-width: none;
    }
    .me-colorist-global {
      padding-top: 0;
    }
    .me-colorist-global :global(.me-slider) {
      --me-label-w: 8.5ch;
    }
    .me-colorist-global :global(:is(.me-slider-value, .me-slider-value-input)) {
      width: 5.5ch;
    }
  }
  .me-colorist-rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    padding-top: var(--space-2xs);
  }
  .me-hsl-mode {
    display: flex;
    justify-content: center;
    margin-bottom: var(--space-2xs);
  }
  .me-tab-panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    margin-top: var(--space-xs);
  }
  .me-tab-panel.hidden {
    display: none;
  }
  .me-hsl-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
  }
  .me-hsl-group-head {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    margin: var(--space-xs) 0 0;
    font-size: var(--fs-2xs);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
    color: var(--text-muted);
  }
  .me-hsl-group:first-child .me-hsl-group-head {
    margin-top: 0;
  }
</style>
