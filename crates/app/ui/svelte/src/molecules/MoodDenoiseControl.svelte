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
  // Smart view Denoise strip: Sensor (AI) and Classic median noise reduction, each with its own
  // 0–100 strength; the tabs choose which one the slider shows.
  // Classic maps 0..100 to luminance 0..100 and keeps chroma within 25..40 (below the 40 knee
  // where `noise_reduction.rs` starts fading small coloured lights into their surround).
  import { untrack } from 'svelte';
  import Slider from '../Slider.svelte';
  import TabStrip from '../TabStrip.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import { traySelectionCount } from '../lib/tray-selection.svelte.js';
  import { coreStore, manualEdit, manualEditStore } from '../lib/store-bridge.js';
  import { GLIDE } from '../lib/glide-meta.js';
  import { t } from '../lib/i18n.js';

  let { smartNr = false, onclearsmartnr } = $props();

  const denoising = $derived(
    !!$manualEditStore?.adjustments?.ai_denoise?.enabled && !!$manualEditStore?.denoisePending,
  );

  const MODE_KEY = 'redlnx.mood.denoiseMode';
  const DEFAULT_TOGGLE_STRENGTH = 50;
  const CLASSIC_COLOR_BASE = 25;
  const CLASSIC_COLOR_SPAN = 15;

  const classicColorFor = (luma) => Math.round(CLASSIC_COLOR_BASE + (luma / 100) * CLASSIC_COLOR_SPAN);

  function readPreferred() {
    try {
      return localStorage.getItem(MODE_KEY) === 'classic' ? 'classic' : 'sensor';
    } catch (_) {
      return 'sensor';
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
  const sensorMosaic = $derived($manualEditStore?.sensorMosaic !== false);
  const canSensor = $derived(!renderedSource && sensorMosaic);
  const sensorDisabledTip = $derived(
    renderedSource
      ? t('manualEdit.rawOnly')
      : !sensorMosaic
        ? t('manualEdit.detail.aiDenoiseNeedsMosaic')
        : null,
  );

  const aiStrength = $derived(
    $manualEditStore?.adjustments?.ai_denoise?.enabled
      ? Number($manualEditStore.adjustments.ai_denoise.strength) || 0
      : 0,
  );
  const classicLuma = $derived(Number($manualEditStore?.adjustments?.noise_reduction?.luminance) || 0);

  let preferred = $state(readPreferred());
  let mode = $state(readPreferred());
  let lastStrength = DEFAULT_TOGGLE_STRENGTH;
  let clearingLegacy = false;

  // A photo opens on the denoise it carries; the tab chosen then stays until the next photo.
  $effect(() => {
    void openPath;
    const sensorAvailable = canSensor;
    untrack(() => {
      if (!sensorAvailable) {
        mode = 'classic';
      } else if (aiStrength > 0 && classicLuma === 0) {
        mode = 'sensor';
      } else if (classicLuma > 0 && aiStrength === 0) {
        mode = 'classic';
      } else {
        mode = preferred;
      }
    });
  });

  const markedCount = $derived(traySelectionCount());
  const canApplyMarked = $derived(mode === 'sensor' && canSensor && aiStrength > 0 && markedCount > 1);

  const activeStrength = $derived(mode === 'sensor' ? aiStrength : classicLuma);
  const isOn = $derived(activeStrength > 0);

  $effect(() => {
    if (activeStrength > 0) lastStrength = Math.round(activeStrength);
  });

  // A photo that still carries the legacy boolean `mood.smart_nr` drops that flag
  // before direct strength edits land so Mood recipes do not overwrite them.
  function dropLegacySmartNr() {
    if (!smartNr || clearingLegacy) return null;
    clearingLegacy = true;
    return Promise.resolve(onclearsmartnr?.()).finally(() => {
      clearingLegacy = false;
    });
  }

  function applyValue(targetMode, value, meta = null) {
    if (!hasPhoto) return;
    const strength = Math.round(Math.max(0, Math.min(100, Number(value) || 0)));
    if (strength > 0) lastStrength = strength;
    const writeNow = () => {
      if (targetMode === 'sensor') {
        manualEdit.setAiDenoiseStrength(strength, $coreStore.settings?.aiDenoiseModel);
      } else {
        manualEdit.setAdjustmentsPaths(
          [
            ['noise_reduction.luminance', strength],
            ['color_noise_reduction.amount', classicColorFor(strength)],
          ],
          'noise_reduction.luminance',
          meta,
        );
      }
    };
    const pending = dropLegacySmartNr();
    if (pending) void pending.then(writeNow);
    else writeNow();
  }

  function selectMode(next) {
    if (next === mode || (next === 'sensor' && !canSensor)) return;
    preferred = next;
    mode = next;
    savePreferred(next);
  }

  function toggleQuick() {
    if (!hasPhoto) return;
    applyValue(mode, isOn ? 0 : lastStrength, GLIDE);
  }

  const tabs = $derived([
    { key: 'sensor', label: t('mood.denoise.sensor'), disabled: !canSensor },
    { key: 'classic', label: t('mood.denoise.classic') },
  ]);

  const sliderSpec = $derived(
    mode === 'sensor'
      ? {
          field: 'ai_denoise_strength',
          labelKey: 'manualEdit.detail.aiDenoiseSection',
          hideLabel: true,
          min: 0,
          max: 100,
          step: 1,
          defaultValue: 0,
          read: (state) => (state?.adjustments?.ai_denoise?.enabled ? state.adjustments.ai_denoise.strength : 0),
          commit: (value, _store, meta) => applyValue('sensor', value, meta),
        }
      : {
          path: 'noise_reduction.luminance',
          labelKey: 'manualEdit.detail.nrSection',
          hideLabel: true,
          min: 0,
          max: 100,
          step: 1,
          defaultValue: 0,
          read: (state) => state?.adjustments?.noise_reduction?.luminance ?? 0,
          commit: (value, _store, meta) => applyValue('classic', value, meta),
        },
  );
</script>

<div class="mood-denoise" class:is-on={isOn} class:is-sensor={mode === 'sensor'} role="group" aria-label={t('mood.denoise.label')}>
  <div class="mood-denoise-head">
    <button
      type="button"
      class="mood-denoise-toggle"
      disabled={!hasPhoto}
      aria-pressed={isOn}
      aria-label={t(mode === 'sensor' ? 'manualEdit.detail.aiDenoiseSection' : 'manualEdit.detail.nrSection')}
      title={sensorDisabledTip ?? t(mode === 'sensor' ? 'manualEdit.detail.aiDenoiseSection' : 'manualEdit.detail.nrSection')}
      onclick={toggleQuick}
    >
      <svg class="mood-denoise-spark" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M10.4 0.8 2.4 8.9h4.8L5.1 15.2l8.5-8.5H8.7Z" />
      </svg>
      <span class="mood-denoise-name">{t('mood.denoise.label')}</span>
    </button>
    {#if canApplyMarked}
      <button
        type="button"
        class="mood-denoise-apply"
        aria-label={t('mood.denoise.applyMarked', { n: markedCount })}
        title={t('mood.denoise.applyMarked', { n: markedCount })}
        onclick={() => window.dispatchEvent(new CustomEvent('redlnx:ai-denoise-apply-marked'))}
      >
        <MenuIcon name="batch" size={14} />
      </button>
    {/if}
    <div class="mood-denoise-tabs" title={sensorDisabledTip}>
      <TabStrip {tabs} active={mode} onselect={selectMode} />
    </div>
  </div>
  <div class="mood-denoise-slider" class:is-inert={!hasPhoto} inert={!hasPhoto}>
    <Slider spec={sliderSpec} variant="develop" />
  </div>
  {#if denoising}
    <div class="mood-denoise-busy">
      <Spinner size="var(--space-md)" label={t('manualEdit.zoom.denoising')} />
    </div>
  {/if}
</div>

<style>
  .mood-denoise {
    --denoise-ink: var(--text-muted);
    --denoise-burn: 0%;
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    min-width: 0;
    padding: var(--space-3xs) var(--space-2xs);
    background: linear-gradient(
      115deg,
      var(--bg-input) 45%,
      color-mix(in srgb, var(--primary) var(--denoise-burn), var(--bg-input))
    );
    border: 1px solid var(--border);
    border-radius: var(--radius);
    transition: border-color var(--dur-base) var(--ease-out);
  }
  .mood-denoise-busy {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    border-radius: inherit;
    background: color-mix(in srgb, var(--bg) 60%, transparent);
    pointer-events: none;
  }
  .mood-denoise.is-on {
    --denoise-ink: var(--primary);
    --denoise-burn: 16%;
    border-color: var(--primary-border);
  }
  .mood-denoise-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .mood-denoise-toggle {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-3xs);
    height: var(--space-lg);
    padding: 0 var(--space-3xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--denoise-ink);
    cursor: pointer;
  }
  .mood-denoise-name {
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
    font-weight: 600;
    letter-spacing: var(--track-tight);
    text-transform: uppercase;
    white-space: nowrap;
  }
  .mood-denoise-apply {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    margin-right: auto;
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease-hover);
  }
  .mood-denoise-apply:hover {
    color: var(--primary);
  }
  .mood-denoise-apply:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .mood-denoise-toggle:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .mood-denoise-toggle:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .mood-denoise-spark {
    width: var(--space-sm);
    height: var(--space-sm);
    flex: none;
    fill: currentColor;
    transition:
      fill var(--dur-fast) var(--ease-hover),
      transform var(--dur-base) var(--ease-out);
  }
  .mood-denoise.is-on.is-sensor .mood-denoise-spark {
    transform: scale(1.12);
  }
  .mood-denoise-tabs {
    flex: 0 1 auto;
    min-width: 0;
  }
  .mood-denoise-tabs :global(.me-tabstrip-tab) {
    padding: var(--space-3xs) var(--space-2xs);
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
    letter-spacing: var(--track-tight);
    text-transform: uppercase;
  }
  .mood-denoise-slider {
    min-width: 0;
  }
  .mood-denoise-slider.is-inert {
    opacity: 0.4;
  }
  .mood-denoise-slider :global(.me-slider) {
    --me-value-w: 3.5ch;
  }
</style>
