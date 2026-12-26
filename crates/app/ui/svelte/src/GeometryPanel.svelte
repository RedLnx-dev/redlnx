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
  import { onMount, untrack } from 'svelte';
  import Slider from './Slider.svelte';
  import AdvancedDisclosure from './AdvancedDisclosure.svelte';
  import Button from './atoms/Button.svelte';
  import { ICONS } from '../../icons.js';
  import AspectRatioChips from './molecules/AspectRatioChips.svelte';
  import AutoCropControl from './molecules/AutoCropControl.svelte';
  import CropGuidePicker from './molecules/CropGuidePicker.svelte';
  import StraightenDial from './molecules/StraightenDial.svelte';
  import UprightControls from './molecules/UprightControls.svelte';
  import Spinner from './atoms/Spinner.svelte';
  import { autoCropState } from './lib/auto-crop-state.svelte.js';
  import LensPanel from './LensPanel.svelte';
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import { cropMode, toggleCropTool } from './lib/crop-mode.svelte.js';
  import { applyStraighten, cropIsConstrained, setCropConstrained, straightenOf } from './lib/crop-apply.js';
  import { autoStraighten, geometryUiState } from './lib/geometry-ui-state.svelte.js';
  import { formatShortcut, listActions, subscribeShortcuts } from './lib/shortcut-bridge.js';
  import { invoke } from '../../core/tauri.js';
  import { showToast } from '../../shared/toast.js';
  import { t } from './lib/i18n.js';

  const PERSPECTIVE_MAIN = [
    { path: 'transform.perspective.vertical', labelKey: 'manualEdit.geometry.perspectiveVertical', min: -100, max: 100, step: 1, defaultValue: 0, float: true },
    { path: 'transform.perspective.horizontal', labelKey: 'manualEdit.geometry.perspectiveHorizontal', min: -100, max: 100, step: 1, defaultValue: 0, float: true },
  ];
  const PERSPECTIVE_DISCLOSURE_MAIN = { path: 'transform.perspective.rotate', labelKey: 'manualEdit.geometry.perspectiveRotate', min: -180, max: 180, step: 0.1, defaultValue: 0, float: true, suffix: '°' };
  const PERSPECTIVE_ADVANCED = [
    { path: 'transform.perspective.scale', labelKey: 'manualEdit.geometry.perspectiveScale', min: 50, max: 150, step: 1, defaultValue: 100, float: true },
    { path: 'transform.perspective.aspect', labelKey: 'manualEdit.geometry.perspectiveAspect', min: -100, max: 100, step: 1, defaultValue: 0, float: true },
    { path: 'transform.perspective.offset_x', labelKey: 'manualEdit.geometry.perspectiveX', min: -100, max: 100, step: 1, defaultValue: 0, float: true },
    { path: 'transform.perspective.offset_y', labelKey: 'manualEdit.geometry.perspectiveY', min: -100, max: 100, step: 1, defaultValue: 0, float: true },
  ];

  const CONSTRAIN_CROP = { path: 'transform.crop.constrain_to_image', labelKey: 'manualEdit.geometry.constrainCrop' };
  const FLIP_H = { path: 'transform.flip_horizontal', labelKey: 'manualEdit.geometry.flipH' };
  const FLIP_V = { path: 'transform.flip_vertical', labelKey: 'manualEdit.geometry.flipV' };

  let uprightOpen = $state(true);
  let perspectiveOpen = $state(false);
  let lensOpen = $state(true);

  let shortcutRevision = $state(0);
  onMount(() => subscribeShortcuts((next) => (shortcutRevision = next)));
  const cropShortcut = $derived.by(() => {
    void shortcutRevision;
    const action = listActions({ context: 'develop' }).find((entry) => entry.id === 'develop.cropTool');
    return formatShortcut(action?.shortcut);
  });
  const straightenShortcut = $derived.by(() => {
    void shortcutRevision;
    const action = listActions({ context: 'develop' }).find((entry) => entry.id === 'develop.autoStraighten');
    return formatShortcut(action?.shortcut);
  });

  const set = (path, v) => manualEdit.setAdjustmentsPath(path, v);

  // Upright can write keystone past ±100 and the render takes any value, so
  // the range grows to the written value. It only grows on one photo: a range
  // that shrank with the value would rescale under the dragging thumb.
  const KEYSTONE_REACH = 100;
  let keystoneReach = $state(KEYSTONE_REACH);
  let keystonePhoto = null;
  $effect(() => {
    const photo = $manualEditStore?.photoPath ?? null;
    const perspective = $manualEditStore?.adjustments?.transform?.perspective;
    const written = Math.max(
      Math.abs(Number(perspective?.vertical) || 0),
      Math.abs(Number(perspective?.horizontal) || 0),
    );
    const reach = photo === keystonePhoto ? untrack(() => keystoneReach) : KEYSTONE_REACH;
    keystonePhoto = photo;
    keystoneReach = Math.max(reach, Math.ceil(written / 50) * 50);
  });
  const perspectiveMain = $derived(
    PERSPECTIVE_MAIN.map((spec) => ({ ...spec, min: -keystoneReach, max: keystoneReach })),
  );
  let turning = $state(false);
  async function rotateQuarterTurn(clockwise) {
    const adjustments = manualEdit.getState().adjustments;
    if (!adjustments?.transform || turning) return;
    turning = true;
    try {
      const turned = await invoke('rotate_quarter_turn', {
        transform: adjustments.transform,
        masks: adjustments.masks ?? [],
        spots: adjustments.spots ?? [],
        clockwise,
      });
      manualEdit.setAdjustmentsPaths([
        ['transform', turned.transform],
        ['masks', turned.masks],
        ['spots', turned.spots],
      ], 'transform.orientation');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      turning = false;
    }
  }

  function resetCrop() {
    manualEdit.setAdjustmentsPaths([
      ['transform.crop.top', 0],
      ['transform.crop.left', 0],
      ['transform.crop.bottom', 1],
      ['transform.crop.right', 1],
      ['transform.crop.angle', 0],
      ['transform.rotation', 0],
      ['transform.crop.enabled', false],
    ], 'transform');
  }
  function resetPerspective() {
    keystoneReach = KEYSTONE_REACH;
    // An automatic mode left on neutral sliders is solved again by the render.
    manualEdit.setAdjustmentsPaths([
      ['transform.upright_mode', 'Off'],
      ['transform.perspective.vertical', 0],
      ['transform.perspective.horizontal', 0],
      ['transform.perspective.rotate', 0],
      ['transform.perspective.scale', 100],
      ['transform.perspective.aspect', 0],
      ['transform.perspective.offset_x', 0],
      ['transform.perspective.offset_y', 0],
    ], 'transform');
  }
</script>

<div class="me-geometry">
  <!-- Crop, straighten, upright and lens are the work; each block names
       itself, keeps its reset in the same corner, and shows only what the
       moment needs (the guides ride the crop overlay, so they appear with it). -->
  <section class="me-geo-block me-geo-island">
    <div class="me-geo-head">
      <span class="me-geo-title">{t('manualEdit.geometry.cropSection')}</span>
      <button type="button" class="me-geo-reset" aria-label={t('manualEdit.geometry.resetCrop')} onclick={resetCrop}>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8a4.5 4.5 0 1 0 1.3-3.2M3.5 2.5v2.8h2.8" /></svg>
      </button>
    </div>
    <div class="me-crop-actions">
      <button
        type="button"
        class="me-crop-toggle"
        class:is-active={cropMode.active}
        aria-pressed={cropMode.active}
        title={cropShortcut ? `${t('manualEdit.geometry.enterCrop')} [${cropShortcut}]` : null}
        onclick={toggleCropTool}
      >
        <span class="me-crop-toggle-dot"></span>
        {cropMode.active ? t('manualEdit.geometry.exitCrop') : t('manualEdit.geometry.enterCrop')}
        {#if cropShortcut}
          <span class="me-crop-toggle-key">[{cropShortcut}]</span>
        {/if}
      </button>
      <AutoCropControl />
    </div>
    <div class="me-crop-ratios" class:is-busy={autoCropState.pending} aria-busy={autoCropState.pending}>
      <AspectRatioChips />
      {#if autoCropState.pending}
        <div class="me-crop-busy">
          <Spinner size="var(--space-lg)" label={t('manualEdit.geometry.autoCropWorking')} />
        </div>
      {/if}
    </div>
    <!-- The frame tools on the left, the constraint as a small flag on the right. -->
    <div class="me-crop-row">
      <span class="me-frame-tools">
        {#each ['rotateLeft', 'rotateRight'] as icon (icon)}
          <Button variant="secondary" disabled={turning} aria-label={t(`manualEdit.geometry.${icon}`)}
            onclick={() => rotateQuarterTurn(icon === 'rotateRight')}>
            <span class="me-flip" aria-hidden="true">{@html ICONS[icon](18)}</span>
          </Button>
        {/each}
        {#each [FLIP_H, FLIP_V] as spec, index (spec.path)}
          {@const pressed = !!$manualEditStore?.adjustments?.transform?.[index === 0 ? 'flip_horizontal' : 'flip_vertical']}
          <Button variant="ghost" selected={pressed} aria-pressed={pressed}
            aria-label={t(spec.labelKey)} onclick={() => set(spec.path, !pressed)}>
            <span class="me-flip" aria-hidden="true">{@html index === 0 ? ICONS.flipHorizontal(18) : ICONS.flipVertical(18)}</span>
          </Button>
        {/each}
      </span>
      <label class="me-constrain">
        <span>{t(CONSTRAIN_CROP.labelKey)}</span>
        <input
          type="checkbox"
          checked={cropIsConstrained($manualEditStore?.adjustments)}
          onchange={(event) => setCropConstrained(event.currentTarget.checked)}
        />
      </label>
    </div>
    {#if cropMode.active}
      <div class="me-crop-guides">
        <span class="me-geo-subtitle">{t('manualEdit.geometry.guidesSection')}</span>
        <CropGuidePicker />
      </div>
    {/if}
  </section>

  <section class="me-geo-island">
    <StraightenDial
      value={straightenOf($manualEditStore?.adjustments?.transform)}
      onchange={applyStraighten}
      onauto={autoStraighten}
      autoBusy={geometryUiState.leveling || autoCropState.pending}
      autoTitle={straightenShortcut ? `${t('shortcuts.actions.autoStraighten')} [${straightenShortcut}]` : null}
    />
  </section>

  <section class="me-geo-section me-geo-island" class:is-open={uprightOpen}>
    <div class="me-geo-head">
      <button
        type="button"
        class="me-geo-summary"
        aria-expanded={uprightOpen}
        onclick={() => (uprightOpen = !uprightOpen)}
      >
        <span class="me-geo-title">{t('manualEdit.geometry.upright')}</span>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m6 4 4 4-4 4" /></svg>
      </button>
      <button type="button" class="me-geo-reset" aria-label={t('manualEdit.geometry.resetPerspective')} onclick={resetPerspective}>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8a4.5 4.5 0 1 0 1.3-3.2M3.5 2.5v2.8h2.8" /></svg>
      </button>
    </div>
    <div class="me-geo-reveal" class:is-open={uprightOpen}>
      <div class="me-geo-reveal-inner" inert={!uprightOpen}>
        <div class="me-geo-body">
          <UprightControls />
          <button
            type="button"
            class="me-geo-summary is-sub"
            class:is-open={perspectiveOpen}
            aria-expanded={perspectiveOpen}
            onclick={() => (perspectiveOpen = !perspectiveOpen)}
          >
            <span>{t('manualEdit.geometry.perspectiveSection')}</span>
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m6 4 4 4-4 4" /></svg>
          </button>
          <div class="me-geo-reveal" class:is-open={perspectiveOpen}>
            <div class="me-geo-reveal-inner" inert={!perspectiveOpen}>
              <div class="me-geo-body">
                {#each perspectiveMain as spec (spec.path)}
                  <Slider {spec} variant="develop" />
                {/each}
                <AdvancedDisclosure storageKey="geometry.perspective">
                  {#snippet trigger()}
                    <Slider spec={PERSPECTIVE_DISCLOSURE_MAIN} variant="develop" />
                  {/snippet}
                  {#each PERSPECTIVE_ADVANCED as spec (spec.path)}
                    <Slider {spec} variant="develop" />
                  {/each}
                </AdvancedDisclosure>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
  </section>

  <section class="me-geo-section me-geo-island" class:is-open={lensOpen}>
    <div class="me-geo-head">
      <button
        type="button"
        class="me-geo-summary"
        aria-expanded={lensOpen}
        onclick={() => (lensOpen = !lensOpen)}
      >
        <span class="me-geo-title">{t('manualEdit.geometry.lensSection')}</span>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m6 4 4 4-4 4" /></svg>
      </button>
    </div>
    <div class="me-geo-reveal" class:is-open={lensOpen}>
      <div class="me-geo-reveal-inner" inert={!lensOpen}>
        <LensPanel />
      </div>
    </div>
  </section>
</div>

<style>
  .me-geometry {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    padding: var(--space-2xs) var(--space-sm) var(--space-xs);
  }
  .me-geo-island {
    padding: var(--space-xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }
  .me-geo-section.me-geo-island {
    padding-block: var(--space-3xs);
  }
  .me-geo-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
  }
  .me-crop-ratios {
    position: relative;
  }
  .me-crop-ratios.is-busy {
    pointer-events: none;
  }
  .me-crop-busy {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--bg) 60%, transparent);
  }
  .me-geo-head {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-lg);
  }
  .me-geo-head > .me-geo-title,
  .me-geo-head > .me-geo-summary {
    flex: 1 1 auto;
  }
  .me-geo-title {
    color: var(--text);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }
  .me-geo-subtitle {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }
  .me-geo-reset {
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }
  .me-geo-reset:hover,
  .me-geo-reset:focus-visible {
    color: var(--text-bright);
    border-color: var(--border-light);
    outline: none;
  }
  .me-geo-reset svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .me-geo-summary {
    display: flex;
    width: 100%;
    min-width: 0;
    align-items: center;
    justify-content: space-between;
    cursor: pointer;
    padding: var(--space-2xs) 0;
    font-size: var(--fs-2xs);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
    color: var(--text-muted);
    text-align: left;
    background: transparent;
    border: 0;
  }
  .me-geo-summary:hover,
  .me-geo-summary:focus-visible {
    color: var(--text-bright);
  }
  .me-geo-summary:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .me-geo-summary svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
    transition: transform var(--dur-base) var(--ease-out);
  }
  .me-geo-section.is-open > .me-geo-head > .me-geo-summary svg,
  .me-geo-summary.is-sub.is-open svg {
    transform: rotate(90deg);
  }
  .me-geo-summary.is-sub {
    padding-block: var(--space-3xs);
  }
  .me-geo-reveal {
    display: none;
  }
  .me-geo-reveal.is-open {
    display: block;
    animation: geo-reveal-in var(--dur-base) var(--ease-out) both;
  }
  .me-geo-reveal-inner {
    display: block;
    min-width: 0;
  }
  @keyframes geo-reveal-in {
    from {
      opacity: 0;
      transform: translateX(var(--space-2xs));
    }
    to {
      opacity: 1;
      transform: none;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .me-geo-reveal.is-open {
      animation: none;
    }
  }
  .me-geo-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding-bottom: var(--space-2xs);
  }
  .me-crop-actions {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2xs);
    align-items: start;
  }
  .me-crop-actions :global(.kit-btn) {
    min-height: var(--space-lg);
  }
  .me-crop-toggle-key {
    color: var(--text-muted);
  }
  .me-crop-toggle.is-active .me-crop-toggle-key {
    color: currentColor;
  }
  .me-crop-toggle {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2xs);
    width: 100%;
    min-height: var(--space-lg);
    padding: var(--space-2xs) var(--space-sm);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
    color: var(--text);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    cursor: pointer;
  }
  .me-crop-toggle:hover {
    border-color: var(--primary);
  }
  .me-crop-toggle.is-active {
    color: var(--primary-contrast);
    background: var(--primary);
    border-color: var(--primary);
  }
  .me-crop-toggle-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    border: 1px solid currentColor;
  }
  .me-crop-toggle.is-active .me-crop-toggle-dot {
    background: currentColor;
  }
  .me-crop-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
  }
  .me-frame-tools {
    display: inline-flex;
    flex: none;
    gap: var(--space-3xs);
  }
  .me-frame-tools :global(.kit-btn) {
    width: calc(var(--space-lg) + var(--space-2xs));
    min-width: 0;
    padding: 0;
  }
  .me-constrain {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    white-space: nowrap;
    cursor: pointer;
  }
  .me-constrain input {
    accent-color: var(--primary);
  }
  .me-constrain:hover {
    color: var(--text);
  }
  .me-flip {
    display: flex;
  }
  .me-crop-guides {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding-top: var(--space-2xs);
    border-top: 1px dashed var(--border);
  }
</style>
