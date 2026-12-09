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
  // Smart view Color Correction workspace: the grading wheel and the Colorist wheel
  // paired at the top (resizable height and split), followed by global Colorist levers
  // and the six colour bands (two columns when the rail is wide enough).
  import ChromaticControls from '../ChromaticControls.svelte';
  import ColoristWheel from '../ColoristWheel.svelte';
  import Slider from '../Slider.svelte';
  import ColorSwatch from '../atoms/ColorSwatch.svelte';
  import MoodWheel from '../motion/MoodWheel.svelte';
  import {
    COLORIST_DEPTH,
    COLORIST_GROUPS,
    COLORIST_KEYS,
    COLORIST_SKIN,
  } from '../lib/colorist-specs.js';
  import {
    clearHeight,
    clearSplit,
    dragHeight,
    dragSplit,
    loadHeight,
    loadSplit,
  } from '../lib/height-drag.js';
  import { t } from '../lib/i18n.js';
  import { switchColourMode } from '../../features/manual-edit/api.js';
  import { showToast } from '../../shared/toast.js';

  let { shown, oninput, oncommit } = $props();

  // The first Colorist edit on a photo outside Colorist carries its colour
  // there first (the HSL panel's switch), in the edit's own history step; the
  // edit asked meanwhile follows it.
  let carrying = null;
  let held = null;
  function intoColorist(spec) {
    const commit = (value, store, meta) => {
      if ((store.getState().adjustments?.colour_mode ?? 'Classic') === 'Colorist') return spec.commit(value, store, meta);
      held = () => commit(value, store, meta);
      if (carrying) return;
      const before = store.getState();
      carrying = switchColourMode('Colorist', before)
        .then((develop) => {
          const now = store.getState();
          if (now.photoPath !== before.photoPath) held = null;
          else if (now.adjustments === before.adjustments) {
            store.setAdjustments(develop, null, store.ADJUSTMENTS_FROM_USER, spec.path);
          }
        })
        .catch((error) => {
          held = null;
          showToast(String(error), 'error');
        })
        .finally(() => {
          carrying = null;
          const next = held;
          held = null;
          next?.();
        });
    };
    return { ...spec, commit };
  }
  const SKIN = intoColorist(COLORIST_SKIN);
  const DEPTH = intoColorist(COLORIST_DEPTH);
  const GROUPS = COLORIST_GROUPS.map((group) => ({ ...group, specs: group.specs.map(intoColorist) }));

  const WHEELS_HEIGHT_KEY = 'redlnx.mood.colorWheelsHeight';
  const WHEELS_HEIGHT = { initial: 212, min: 136, max: 360 };
  const WHEELS_SPLIT_KEY = 'redlnx.mood.colorWheelsSplit';
  const WHEELS_SPLIT = { initial: 0.5, min: 0.32, max: 0.68 };

  let coloristFocus = $state(-1);
  const leaveColour = (index) => {
    if (coloristFocus === index) coloristFocus = -1;
  };

  let wheelsCard = null;
  const setWheelsHeight = (height) =>
    wheelsCard?.style.setProperty('--mood-color-wheels-height', `${height}px`);
  const setWheelsSplit = (share) =>
    wheelsCard?.style.setProperty('--mood-color-split', `${share * 100}%`);

  function applyWheelsLayout(node) {
    wheelsCard = node;
    setWheelsHeight(loadHeight(WHEELS_HEIGHT_KEY, WHEELS_HEIGHT.min, WHEELS_HEIGHT.max) ?? WHEELS_HEIGHT.initial);
    setWheelsSplit(loadSplit(WHEELS_SPLIT_KEY, WHEELS_SPLIT));
  }

  function startWheelsSplit(event) {
    if (event.detail >= 2) {
      event.preventDefault();
      clearSplit(WHEELS_SPLIT_KEY);
      setWheelsSplit(WHEELS_SPLIT.initial);
      return;
    }
    dragSplit(event, {
      container: wheelsCard,
      key: WHEELS_SPLIT_KEY,
      cssVar: '--mood-color-split',
      ...WHEELS_SPLIT,
      apply: setWheelsSplit,
    });
  }

  function startWheelsResize(event) {
    if (event.detail >= 2) {
      event.preventDefault();
      clearHeight(WHEELS_HEIGHT_KEY);
      setWheelsHeight(WHEELS_HEIGHT.initial);
      return;
    }
    const stage = wheelsCard?.querySelector('.mood-color-wheel-stage');
    if (!stage) return;
    dragHeight(event, {
      key: WHEELS_HEIGHT_KEY,
      start: stage.getBoundingClientRect().height,
      min: WHEELS_HEIGHT.min,
      max: WHEELS_HEIGHT.max,
      apply: setWheelsHeight,
    });
  }
</script>

<div class="mood-color-pane">
  <div class="mood-color-wheels" use:applyWheelsLayout>
    <section class="mood-color-cell">
      <header class="mood-color-cell-head">{t('manualEdit.panels.colorGrading')}</header>
      <div class="mood-color-wheel-stage">
        <MoodWheel value={shown} {oninput} {oncommit} />
      </div>
    </section>
    <div
      class="mood-color-split"
      role="separator"
      aria-orientation="vertical"
      aria-label={t('mood.resize')}
      onpointerdown={startWheelsSplit}
    ></div>
    <section class="mood-color-cell">
      <header class="mood-color-cell-head">{t('manualEdit.colorMode.colorist')}</header>
      <div class="mood-color-wheel-stage is-vector">
        <ColoristWheel colours={COLORIST_KEYS} focus={coloristFocus} frameless />
      </div>
    </section>
    <div
      class="mood-color-resize"
      role="separator"
      aria-orientation="horizontal"
      aria-label={t('mood.resize')}
      onpointerdown={startWheelsResize}
    ></div>
  </div>

  <div class="mood-color-global" role="group" aria-label={t('manualEdit.colorGrading.global')}>
    <Slider spec={SKIN} variant="develop" />
    <Slider spec={DEPTH} variant="develop" />
  </div>

  <div class="mood-color-bands">
    <div class="mood-color-grid">
      {#each GROUPS as group, index (group.key)}
        <div
          class="mood-color-band"
          role="group"
          aria-label={t(`manualEdit.hsl.color.${group.key}`)}
          onpointerenter={() => (coloristFocus = index)}
          onpointerleave={() => leaveColour(index)}
          onfocusin={() => (coloristFocus = index)}
          onfocusout={() => leaveColour(index)}
        >
          <div class="mood-color-band-head">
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
</div>

<style>
  .mood-color-pane {
    --colorist-depth-track: linear-gradient(
      to right,
      var(--slider-swatch-neutral),
      color-mix(in srgb, var(--slider-swatch-neutral) 25%, var(--hsl-luminance-shadow))
    );
    container-type: inline-size;
    container-name: mood-color;
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
  }
  .mood-color-pane :global(.me-slider) {
    --me-label-w: 11ch;
    --me-value-w: auto;
  }
  .mood-color-pane :global(:is(.me-slider-value, .me-slider-value-input)) {
    width: 6.5ch;
  }
  .mood-color-pane :global(.me-slider-value) {
    height: calc(1em + 2 * var(--me-value-hit));
  }
  .mood-color-wheels,
  .mood-color-global {
    flex: none;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-subtle);
  }
  .mood-color-wheels {
    display: grid;
    grid-template-columns: minmax(0, var(--mood-color-split, 50%)) var(--space-xs) minmax(0, 1fr);
    row-gap: var(--space-2xs);
    padding: var(--space-xs) var(--space-xs) 0;
  }
  .mood-color-cell {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    min-width: 0;
  }
  .mood-color-cell-head {
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: var(--fs-2xs);
    font-weight: 600;
    line-height: 1;
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .mood-color-wheel-stage {
    height: var(--mood-color-wheels-height, 184px);
    min-width: 0;
    min-height: 0;
  }
  .mood-color-wheel-stage :global(.mood-wheel) {
    height: 100%;
  }
  .mood-color-wheel-stage.is-vector {
    display: flex;
    align-items: stretch;
    justify-content: stretch;
  }
  .mood-color-wheel-stage.is-vector :global(.colorist-wheel) {
    width: 100%;
    height: 100%;
    aspect-ratio: auto;
    margin: 0;
  }
  .mood-color-split {
    position: relative;
    cursor: col-resize;
    touch-action: none;
  }
  .mood-color-split::after {
    content: '';
    position: absolute;
    inset-block: 50%;
    left: 50%;
    width: 2px;
    height: var(--space-lg);
    border-radius: var(--radius-pill);
    background: var(--primary);
    opacity: 0;
    transform: translate(-50%, -50%);
    transition: opacity var(--dur-fast) var(--ease-hover);
  }
  .mood-color-split:hover {
    background: var(--primary-bg);
  }
  .mood-color-split:hover::after {
    opacity: 1;
  }
  .mood-color-resize {
    position: relative;
    grid-column: 1 / -1;
    height: var(--space-xs);
    cursor: row-resize;
    touch-action: none;
  }
  .mood-color-resize::after {
    content: '';
    position: absolute;
    top: 50%;
    left: 50%;
    width: var(--space-lg);
    height: 2px;
    border-radius: var(--radius-pill);
    background: var(--primary);
    opacity: 0;
    transform: translate(-50%, -50%);
    transition: opacity var(--dur-fast) var(--ease-hover);
  }
  .mood-color-resize:hover {
    background: var(--primary-bg);
  }
  .mood-color-resize:hover::after {
    opacity: 1;
  }
  .mood-color-global {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-2xs) var(--space-xs);
  }
  .mood-color-global :global(.me-slider) {
    --me-label-w: clamp(11ch, 36%, 16ch);
  }
  .mood-color-global :global(:is(.me-slider-value, .me-slider-value-input)) {
    width: 5.5ch;
  }
  @container mood-color (min-width: 560px) {
    .mood-color-global {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: var(--space-md);
    }
    .mood-color-global :global(.me-slider) {
      --me-label-w: auto;
    }
    .mood-color-global :global(.me-slider:nth-child(2)) {
      padding-left: var(--space-sm);
      border-left: 1px solid var(--border);
    }
  }
  .mood-color-bands {
    flex: 1 1 0;
    min-height: 0;
    overflow-y: auto;
  }
  .mood-color-grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-xs);
  }
  @container mood-color (min-width: 760px) {
    .mood-color-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
  .mood-color-band {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    min-width: 0;
    padding: var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
    transition: border-color var(--dur-fast) var(--ease-hover);
  }
  .mood-color-band:hover,
  .mood-color-band:focus-within {
    border-color: var(--border-light);
  }
  .mood-color-band-head {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    font-size: var(--fs-2xs);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
    color: var(--text-muted);
  }
</style>
