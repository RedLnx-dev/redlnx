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
  // Smart view compact Sharpen tile: Optical (Richardson-Lucy edge-masked deconvolution)
  // or Classic USM on a tight two-row card beside Denoise.
  import Slider from '../Slider.svelte';
  import TabStrip from '../TabStrip.svelte';
  import { manualEdit, manualEditStore } from '../lib/store-bridge.js';
  import { GLIDE } from '../lib/glide-meta.js';
  import { t } from '../lib/i18n.js';

  const MODE_KEY = 'redlnx.mood.sharpenMode';
  const DEFAULT_OPTICAL = 50;
  const DEFAULT_CLASSIC = 60;

  function readPreferred() {
    try {
      return localStorage.getItem(MODE_KEY) === 'classic' ? 'classic' : 'optical';
    } catch (_) {
      return 'optical';
    }
  }

  function savePreferred(next) {
    try {
      localStorage.setItem(MODE_KEY, next);
    } catch (_) {}
  }

  const openPath = $derived($manualEditStore?.photoPath ?? null);
  const hasPhoto = $derived(Boolean($manualEditStore?.adjustments));
  const renderedSource = $derived(Boolean($manualEditStore?.renderedSource));
  const canOptical = $derived(!renderedSource);
  const opticalDisabledTip = $derived(renderedSource ? t('manualEdit.rawOnly') : null);

  const opticalAmount = $derived(Number($manualEditStore?.adjustments?.capture_sharpen?.amount) || 0);
  const classicAmount = $derived(Number($manualEditStore?.adjustments?.sharpening?.amount) || 0);

  let preferred = $state(readPreferred());
  let mode = $state(readPreferred());
  let lastOptical = DEFAULT_OPTICAL;
  let lastClassic = DEFAULT_CLASSIC;

  $effect(() => {
    void openPath;
    if (!canOptical) {
      mode = 'classic';
    } else if (opticalAmount > 0) {
      mode = 'optical';
    } else {
      mode = preferred;
    }
  });

  const activeValue = $derived(mode === 'optical' ? opticalAmount : classicAmount);
  const isOn = $derived(activeValue > 0);

  $effect(() => {
    if (opticalAmount > 0) lastOptical = Math.round(opticalAmount);
  });
  $effect(() => {
    if (classicAmount > 0) lastClassic = Math.round(classicAmount);
  });

  function selectMode(next) {
    if (next === mode || (next === 'optical' && !canOptical)) return;
    preferred = next;
    mode = next;
    savePreferred(next);
  }

  function applyValue(targetMode, value, meta = null) {
    if (!hasPhoto) return;
    const max = targetMode === 'optical' ? 100 : 150;
    const amount = Math.round(Math.max(0, Math.min(max, Number(value) || 0)));
    if (targetMode === 'optical') {
      if (amount > 0) lastOptical = amount;
      const t = amount / 100;
      // Scale PSF sigma and RL iterations with strength so the single Smart slider
      // recovers fine prime micro-contrast at low values and softer optics higher up.
      const entries = [['capture_sharpen.amount', amount]];
      if (amount > 0) {
        entries.push(
          ['capture_sharpen.early_pipeline', true],
          ['capture_sharpen.sigma', Math.round((0.9 + 1.1 * t) * 10) / 10],
          ['capture_sharpen.iterations', Math.round(10 + 8 * t)],
        );
      } else {
        entries.push(
          ['capture_sharpen.sigma', 0.7],
          ['capture_sharpen.iterations', 10],
        );
      }
      manualEdit.setAdjustmentsPaths(entries, 'capture_sharpen.amount', meta);
    } else {
      if (amount > 0) lastClassic = amount;
      const t = amount / 150;
      // Couple radius, detail halo-limit and edge masking so Classic bites cleanly
      // across the full range without haloing edges or amplifying flat bokeh noise.
      const entries = [['sharpening.amount', amount]];
      if (amount > 0) {
        entries.push(
          ['sharpening.radius', Math.round((0.8 + 0.6 * t) * 10) / 10],
          ['sharpening.detail', Math.round(45 + 50 * t)],
          ['sharpening.masking', Math.round(25 + 45 * t)],
        );
      }
      manualEdit.setAdjustmentsPaths(entries, 'sharpening.amount', meta);
    }
  }

  function toggleQuick() {
    if (!hasPhoto) return;
    const target = mode === 'optical' ? (isOn ? 0 : lastOptical) : (isOn ? 0 : lastClassic);
    applyValue(mode, target, GLIDE);
  }

  const tabs = $derived([
    { key: 'optical', label: t('mood.sharpen.optical'), disabled: !canOptical },
    { key: 'classic', label: t('mood.sharpen.classic') },
  ]);

  const sliderSpec = $derived(
    mode === 'optical'
      ? {
          path: 'capture_sharpen.amount',
          labelKey: 'manualEdit.detail.captureSharpenSection',
          hideLabel: true,
          min: 0,
          max: 100,
          step: 1,
          defaultValue: 0,
          read: (state) => state?.adjustments?.capture_sharpen?.amount ?? 0,
          commit: (value, _store, meta) => applyValue('optical', value, meta),
        }
      : {
          path: 'sharpening.amount',
          labelKey: 'manualEdit.detail.sharpeningSection',
          hideLabel: true,
          min: 0,
          max: 150,
          step: 1,
          defaultValue: DEFAULT_CLASSIC,
          read: (state) => state?.adjustments?.sharpening?.amount ?? DEFAULT_CLASSIC,
          commit: (value, _store, meta) => applyValue('classic', value, meta),
        },
  );
</script>

<div class="mood-detail-tile" class:is-on={isOn} class:is-smart={mode === 'optical'} role="group" aria-label={t('mood.sharpen.label')}>
  <div class="mood-detail-head">
    <button
      type="button"
      class="mood-detail-toggle"
      disabled={!hasPhoto}
      aria-pressed={isOn}
      aria-label={t(mode === 'optical' ? 'manualEdit.detail.captureSharpenSection' : 'manualEdit.detail.sharpeningSection')}
      title={opticalDisabledTip ?? t(mode === 'optical' ? 'manualEdit.detail.captureSharpenSection' : 'manualEdit.detail.sharpeningSection')}
      onclick={toggleQuick}
    >
      <svg class="mood-detail-glyph" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M8 1.8 14.2 8 8 14.2 1.8 8 8 1.8Z" />
        <circle cx="8" cy="8" r="1.5" class="core" />
      </svg>
      <span class="mood-detail-name">{t('mood.sharpen.label')}</span>
    </button>
    <div class="mood-detail-tabs" title={opticalDisabledTip}>
      <TabStrip {tabs} active={mode} onselect={selectMode} />
    </div>
  </div>
  <div class="mood-detail-slider" class:is-inert={!hasPhoto} inert={!hasPhoto}>
    <Slider spec={sliderSpec} variant="develop" />
  </div>
</div>

<style>
  .mood-detail-tile {
    --tile-ink: var(--text-muted);
    --tile-burn: 0%;
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    min-width: 0;
    padding: var(--space-3xs) var(--space-2xs);
    background: linear-gradient(
      115deg,
      var(--bg-input) 45%,
      color-mix(in srgb, var(--primary) var(--tile-burn), var(--bg-input))
    );
    border: 1px solid var(--border);
    border-radius: var(--radius);
    transition: border-color var(--dur-base) var(--ease-out);
  }
  .mood-detail-tile.is-on {
    --tile-ink: var(--primary);
    --tile-burn: 16%;
    border-color: var(--primary-border);
  }
  .mood-detail-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .mood-detail-toggle {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-3xs);
    height: var(--space-lg);
    padding: 0 var(--space-3xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--tile-ink);
    cursor: pointer;
  }
  .mood-detail-name {
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
    font-weight: 600;
    letter-spacing: var(--track-tight);
    text-transform: uppercase;
    white-space: nowrap;
  }
  .mood-detail-toggle:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .mood-detail-toggle:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .mood-detail-glyph {
    width: var(--space-sm);
    height: var(--space-sm);
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linejoin: round;
    transition:
      stroke var(--dur-fast) var(--ease-hover),
      transform var(--dur-base) var(--ease-out);
  }
  .mood-detail-glyph .core {
    fill: currentColor;
    stroke: none;
  }
  .mood-detail-tile.is-on.is-smart .mood-detail-glyph {
    transform: scale(1.1);
  }
  .mood-detail-tabs {
    flex: 0 1 auto;
    min-width: 0;
  }
  .mood-detail-tabs :global(.me-tabstrip-tab) {
    padding: var(--space-3xs) var(--space-2xs);
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
    letter-spacing: var(--track-tight);
    text-transform: uppercase;
  }
  .mood-detail-slider {
    min-width: 0;
  }
  .mood-detail-slider.is-inert {
    opacity: 0.4;
  }
  .mood-detail-slider :global(.me-slider) {
    --me-value-w: 3.5ch;
  }
</style>
