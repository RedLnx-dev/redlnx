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
  // Smart companion box beside the Mood rose: Parametric curve + Master / R / G / B point curves,
  // filling the card's resized height cleanly.
  import CurveEditor from '../CurveEditor.svelte';
  import CurveGraphFrame from '../CurveGraphFrame.svelte';
  import ParametricCurveView from '../ParametricCurveView.svelte';
  import TabStrip from '../TabStrip.svelte';
  import ColorSwatch from '../atoms/ColorSwatch.svelte';
  import { PARAMETRIC_SLIDERS, PARAMETRIC_SPLITS } from '../lib/parametric-specs.js';
  import { manualEditStore } from '../lib/store-bridge.js';
  import { t } from '../lib/i18n.js';

  const POINT_CHANNELS = [
    { key: 'master', labelKey: 'manualEdit.toneCurve.channelMaster', path: 'tone_curve_settings.point_curve.points', color: 'var(--text)' },
    { key: 'red', labelKey: 'manualEdit.toneCurve.channelRed', path: 'tone_curve_settings.rgb_curves.red', color: 'var(--slider-swatch-red)', swatchColor: 'var(--slider-swatch-red)' },
    { key: 'green', labelKey: 'manualEdit.toneCurve.channelGreen', path: 'tone_curve_settings.rgb_curves.green', color: 'var(--slider-swatch-green)', swatchColor: 'var(--slider-swatch-green)' },
    { key: 'blue', labelKey: 'manualEdit.toneCurve.channelBlue', path: 'tone_curve_settings.rgb_curves.blue', color: 'var(--slider-swatch-blue)', swatchColor: 'var(--slider-swatch-blue)' },
  ];
  const TABS = [
    { key: 'parametric', labelKey: 'manualEdit.toneCurve.mode.parametric' },
    ...POINT_CHANNELS,
  ];
  const STORAGE_KEY = 'redlnx.mood.toneCurveTab';

  function readTab() {
    try {
      const stored = localStorage.getItem(STORAGE_KEY);
      return TABS.some((tab) => tab.key === stored) ? stored : 'parametric';
    } catch (_) {
      return 'parametric';
    }
  }

  let activeTab = $state(readTab());
  let readout = $state(null);

  const monochrome = $derived(
    Boolean($manualEditStore?.adjustments?.convert_to_grayscale && !$manualEditStore.adjustments.colorize_grayscale),
  );
  const selected = $derived(monochrome && ['red', 'green', 'blue'].includes(activeTab) ? 'master' : activeTab);
  const tabs = $derived(
    TABS.map((tab) => ({
      key: tab.key,
      label: t(tab.labelKey),
      swatchColor: tab.swatchColor,
      disabled: monochrome && Boolean(tab.swatchColor),
    })),
  );
  const activeChannel = $derived(POINT_CHANNELS.find((channel) => channel.key === selected));
  const histogramChannel = $derived(activeChannel && activeChannel.key !== 'master' ? activeChannel.key : 'luma');
  const frameLabel = $derived(t(activeChannel ? activeChannel.labelKey : 'manualEdit.toneCurve.mode.parametric'));

  function selectTab(key) {
    activeTab = key;
    readout = null;
    try {
      localStorage.setItem(STORAGE_KEY, key);
    } catch (_) {}
  }
</script>

{#snippet tabGlyph(tab)}
  {#if tab.key === 'parametric'}
    <svg class="mtc-icon" viewBox="0 0 16 16" aria-hidden="true">
      <path d="M2 12.2C5.2 12.2 5.8 3.8 14 3.4" />
      <path d="M2 14h12" stroke-opacity="0.45" />
      <path d="M5.5 11.4V14M8.5 11.4V14M11.5 11.4V14" />
    </svg>
  {:else if tab.key === 'master'}
    <svg class="mtc-icon" viewBox="0 0 16 16" aria-hidden="true">
      <rect x="2" y="2" width="12" height="12" rx="1" stroke-opacity="0.4" />
      <path d="M2.8 13.2C6 13.2 6.5 8 8 8s2-5.2 5.2-5.2" />
      <circle cx="8" cy="8" r="1.5" fill="currentColor" stroke="none" />
    </svg>
  {:else if tab.swatchColor}
    <ColorSwatch color={tab.swatchColor} />
  {:else}
    {tab.label}
  {/if}
{/snippet}

<div class="mtc" role="group" aria-label={t('mood.curves')}>
  <TabStrip {tabs} active={selected} onselect={selectTab} renderTab={tabGlyph} />
  <div class="mtc-curve">
    <CurveGraphFrame strip={!activeChannel} label={frameLabel} {histogramChannel}>
      {#snippet content(svg)}
        {#if activeChannel}
          <CurveEditor
            {svg}
            spec={{ path: activeChannel.path, channelColor: activeChannel.color, enablePath: 'tone_curve_settings.use_point_curve' }}
            onreadout={(value) => (readout = value)}
          />
        {:else}
          <ParametricCurveView {svg} sliders={PARAMETRIC_SLIDERS} splits={PARAMETRIC_SPLITS} />
        {/if}
      {/snippet}
    </CurveGraphFrame>
    {#if activeChannel && readout}
      <div class="mtc-readout" aria-hidden="true">
        <span>{readout.input}</span>
        <span>/</span>
        <span>{readout.output}</span>
      </div>
    {/if}
  </div>
</div>

<style>
  .mtc {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    min-width: 0;
    min-height: 0;
    height: 100%;
  }
  .mtc-curve {
    position: relative;
    flex: 1 1 0;
    min-height: 0;
  }
  .mtc-curve :global(.curve-frame) {
    width: 100%;
    height: 100%;
    aspect-ratio: auto;
  }
  .mtc-readout {
    position: absolute;
    left: var(--space-2xs);
    bottom: var(--space-2xs);
    display: inline-flex;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
    font-variant-numeric: tabular-nums;
    pointer-events: none;
  }
  .mtc-icon {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.35;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
