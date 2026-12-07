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
  import TabStrip from './TabStrip.svelte';
  import CurveGraphFrame from './CurveGraphFrame.svelte';
  import CurveEditor from './CurveEditor.svelte';
  import ParametricCurveView from './ParametricCurveView.svelte';
  import ColorSwatch from './atoms/ColorSwatch.svelte';
  import { t } from './lib/i18n.js';
  import { manualEditStore } from './lib/store-bridge.js';
  import { PARAMETRIC_SLIDERS, PARAMETRIC_SPLITS } from './lib/parametric-specs.js';

  const POINT_CHANNELS = [
    { key: 'master', labelKey: 'manualEdit.toneCurve.channelMaster', path: 'tone_curve_settings.point_curve.points', color: 'var(--text)' },
    { key: 'red', labelKey: 'manualEdit.toneCurve.channelRed', path: 'tone_curve_settings.rgb_curves.red', color: 'var(--slider-swatch-red)', swatchColor: 'var(--slider-swatch-red)' },
    { key: 'green', labelKey: 'manualEdit.toneCurve.channelGreen', path: 'tone_curve_settings.rgb_curves.green', color: 'var(--slider-swatch-green)', swatchColor: 'var(--slider-swatch-green)' },
    { key: 'blue', labelKey: 'manualEdit.toneCurve.channelBlue', path: 'tone_curve_settings.rgb_curves.blue', color: 'var(--slider-swatch-blue)', swatchColor: 'var(--slider-swatch-blue)' },
  ];
  const CURVE_TABS = [
    { key: 'parametric', labelKey: 'manualEdit.toneCurve.mode.parametric' },
    ...POINT_CHANNELS,
  ];
  const STORAGE_KEY = 'redlnx.manualEdit.toneCurve.tab';

  function readActiveCurve() {
    try {
      const stored = localStorage.getItem(STORAGE_KEY);
      return CURVE_TABS.some((curve) => curve.key === stored) ? stored : 'parametric';
    } catch (_) {
      return 'parametric';
    }
  }

  function selectCurve(key) {
    activeCurve = key;
    readout = null;
    try {
      localStorage.setItem(STORAGE_KEY, key);
    } catch (_) {
      return;
    }
  }

  let activeCurve = $state(readActiveCurve());
  const monochrome = $derived(Boolean($manualEditStore?.adjustments?.convert_to_grayscale && !$manualEditStore.adjustments.colorize_grayscale));
  const selectedCurve = $derived(monochrome && ['red', 'green', 'blue'].includes(activeCurve) ? 'master' : activeCurve);
  let readout = $state(null);
  let hoverZone = $state(null);
  function zoneHover(node, zone) {
    const enter = () => (hoverZone = zone);
    const leave = () => (hoverZone = null);
    node.addEventListener('pointerenter', enter);
    node.addEventListener('pointerleave', leave);
    return {
      destroy() {
        node.removeEventListener('pointerenter', enter);
        node.removeEventListener('pointerleave', leave);
      },
    };
  }
  const curveTabs = $derived(
    CURVE_TABS.map((curve) => ({ key: curve.key, label: t(curve.labelKey), swatchColor: curve.swatchColor, disabled: monochrome && Boolean(curve.swatchColor) })),
  );
  const activeChannel = $derived(POINT_CHANNELS.find((channel) => channel.key === selectedCurve));
  const histogramChannel = $derived(
    activeChannel && activeChannel.key !== 'master' ? activeChannel.key : 'luma',
  );
  const frameLabel = $derived(t(activeChannel ? activeChannel.labelKey : 'manualEdit.toneCurve.mode.parametric'));
</script>

{#snippet channelTab(tab)}
  {#if tab.key === 'parametric'}
    <svg class="me-tab-icon" viewBox="0 0 16 16" aria-hidden="true">
      <path d="M2 12.2C5.2 12.2 5.8 3.8 14 3.4" />
      <path d="M2 14h12" stroke-opacity="0.45" />
      <path d="M5.5 11.4V14M8.5 11.4V14M11.5 11.4V14" />
    </svg>
  {:else if tab.key === 'master'}
    <svg class="me-tab-icon" viewBox="0 0 16 16" aria-hidden="true">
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

<div class="me-tone">
  <TabStrip tabs={curveTabs} active={selectedCurve} onselect={selectCurve} renderTab={channelTab} />
  <CurveGraphFrame strip={!activeChannel} label={frameLabel} {histogramChannel}>
    {#snippet content(svg)}
      {#if activeChannel}
        <CurveEditor {svg} spec={{ path: activeChannel.path, channelColor: activeChannel.color, enablePath: 'tone_curve_settings.use_point_curve' }} onreadout={(value) => (readout = value)} />
      {:else}
        <ParametricCurveView {svg} sliders={PARAMETRIC_SLIDERS} splits={PARAMETRIC_SPLITS} {hoverZone} />
      {/if}
    {/snippet}
  </CurveGraphFrame>
  {#if activeChannel}
    <div class="me-curve-readout">
      <span class="me-curve-readout-label">{t('manualEdit.toneCurve.input')}</span>
      <span class="me-curve-readout-value">{readout ? readout.input : ''}</span>
      <span class="me-curve-readout-label">{t('manualEdit.toneCurve.output')}</span>
      <span class="me-curve-readout-value">{readout ? readout.output : ''}</span>
    </div>
  {/if}
  {#if !activeChannel}
    {#each PARAMETRIC_SLIDERS as spec (spec.path)}
      <div class="me-tone-zone" use:zoneHover={spec.zone}>
        <Slider {spec} variant="develop" />
      </div>
    {/each}
  {/if}
</div>

<style>
  .me-tone {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-2xs) var(--space-sm) var(--space-xs);
  }
  .me-tone-zone {
    display: block;
  }
  .me-tone-zone :global(.me-slider) {
    --me-label-w: 10ch;
  }
  .me-curve-readout {
    display: flex;
    align-items: baseline;
    gap: var(--space-3xs);
    min-height: var(--space-md);
    padding-top: var(--space-3xs);
  }
  .me-curve-readout-label {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-transform: uppercase;
  }
  .me-curve-readout-value {
    min-width: var(--space-lg);
    margin-right: var(--space-xs);
    color: var(--text-bright);
    font-family: var(--mono);
    font-size: var(--fs-2xs);
    font-variant-numeric: tabular-nums;
  }
  .me-tab-icon {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.35;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
