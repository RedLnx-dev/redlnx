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
  import CurveEditor from './CurveEditor.svelte';
  import CurveGraphFrame from './CurveGraphFrame.svelte';
  import Slider from './Slider.svelte';
  import Subsection from './Subsection.svelte';
  import TabStrip from './TabStrip.svelte';
  import ColorSwatch from './atoms/ColorSwatch.svelte';
  import { manualEditStore } from './lib/store-bridge.js';
  import { findMask } from './lib/mask-tree.js';
  import {
    localCurveIsIdentity,
    localCurvePoints,
    maskData,
    maskId,
    withLocalCurvePoints,
  } from './lib/masks.js';
  import { t } from './lib/i18n.js';

  let { mask, onupdate } = $props();
  const id = $derived(maskId(mask));

  // Same four channels, same 0..255 control points and the same render kernel
  // as the global point curve; the selection weight and the seam-local
  // saturation refine are what a local curve adds.
  const CHANNELS = [
    { key: 'main', labelKey: 'manualEdit.toneCurve.channelMaster', color: 'var(--text)' },
    {
      key: 'red',
      labelKey: 'manualEdit.toneCurve.channelRed',
      color: 'var(--slider-swatch-red)',
      swatchColor: 'var(--slider-swatch-red)',
    },
    {
      key: 'green',
      labelKey: 'manualEdit.toneCurve.channelGreen',
      color: 'var(--slider-swatch-green)',
      swatchColor: 'var(--slider-swatch-green)',
    },
    {
      key: 'blue',
      labelKey: 'manualEdit.toneCurve.channelBlue',
      color: 'var(--slider-swatch-blue)',
      swatchColor: 'var(--slider-swatch-blue)',
    },
  ];
  // At full mask weight and amount 100 a local curve is the global kernel, so
  // that is where a curve the user has just drawn starts.
  const REFINE_DEFAULT = 100;

  let channel = $state('main');
  let readout = $state(null);

  const active = $derived(CHANNELS.find((entry) => entry.key === channel) ?? CHANNELS[0]);
  const histogramChannel = $derived(active.key === 'main' ? 'luma' : active.key);
  const adjustments = $derived.by(() => {
    const entry = findMask($manualEditStore?.adjustments?.masks ?? [], id);
    return maskData(entry)?.adjustments ?? null;
  });
  const payload = $derived(adjustments?.curves ?? null);
  const refine = $derived(adjustments?.curve_refine_saturation ?? 0);

  function readPayload(state) {
    const entry = findMask(state?.adjustments?.masks ?? [], id);
    return maskData(entry)?.adjustments?.curves ?? null;
  }

  const curveSpec = $derived({
    // The whole mask tree commits as the one `masks` field, so the drag gesture
    // and its history step are keyed there, not on a per-channel path.
    path: 'masks',
    channelColor: active.color,
    read: (state) => localCurvePoints(readPayload(state), active.key),
    commit: (points) => {
      const previous = payload;
      const next = withLocalCurvePoints(previous, active.key, points);
      const cleared = !next || localCurveIsIdentity(next);
      onupdate?.('adjustments.curves', cleared ? null : next);
      if (!cleared && !previous) {
        onupdate?.('adjustments.curve_refine_saturation', REFINE_DEFAULT);
      }
    },
  });

  const refineSpec = $derived({
    labelKey: 'manualEdit.masks.adjustments.curve_refine_saturation',
    min: 0,
    max: 100,
    step: 1,
    defaultValue: REFINE_DEFAULT,
    read: () => refine,
    commit: (value) => onupdate?.('adjustments.curve_refine_saturation', value),
  });

  const tabs = $derived(
    CHANNELS.map((entry) => ({
      key: entry.key,
      label: t(entry.labelKey),
      swatchColor: entry.swatchColor,
    })),
  );
</script>

{#snippet channelTab(tab)}
  {#if tab.swatchColor}
    <ColorSwatch color={tab.swatchColor} />
  {:else}
    {tab.label}
  {/if}
{/snippet}

<Subsection labelKey="manualEdit.masks.curve.title" />
<TabStrip {tabs} active={active.key} onselect={(key) => (channel = key)} renderTab={channelTab} />
<CurveGraphFrame label={t(active.labelKey)} {histogramChannel}>
  {#snippet content(svg)}
    <CurveEditor {svg} spec={curveSpec} onreadout={(value) => (readout = value)} />
  {/snippet}
</CurveGraphFrame>
<div class="mask-curve-readout">
  <span>{t('manualEdit.toneCurve.input')}</span>
  <span class="mask-curve-readout-value">{readout ? readout.input : ''}</span>
  <span>{t('manualEdit.toneCurve.output')}</span>
  <span class="mask-curve-readout-value">{readout ? readout.output : ''}</span>
</div>
<Slider spec={refineSpec} variant="develop" density="spacious" />

<style>
  .mask-curve-readout {
    display: grid;
    grid-template-columns: auto 1fr auto 1fr;
    gap: var(--space-3xs);
    align-items: baseline;
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.4 var(--mono);
  }
  .mask-curve-readout-value {
    color: var(--text);
  }
</style>
