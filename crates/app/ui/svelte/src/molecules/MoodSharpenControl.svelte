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
  import MoodDetailTile from './MoodDetailTile.svelte';
  import { manualEdit, photoEdit } from '../lib/store-bridge.js';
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

  const openPath = $derived(photoEdit.photoPath ?? null);
  const hasPhoto = $derived(Boolean(photoEdit.adjustments));
  const renderedSource = $derived(Boolean(photoEdit.renderedSource));
  const canOptical = $derived(!renderedSource);
  const opticalDisabledTip = $derived(renderedSource ? t('manualEdit.rawOnly') : null);

  const opticalAmount = $derived(Number(photoEdit.adjustments?.capture_sharpen?.amount) || 0);
  const classicAmount = $derived(Number(photoEdit.adjustments?.sharpening?.amount) || 0);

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

  const toggleLabel = $derived(t(mode === 'optical' ? 'manualEdit.detail.captureSharpenSection' : 'manualEdit.detail.sharpeningSection'));
  const modeTabs = $derived([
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

<MoodDetailTile
  name={t('mood.sharpen.label')}
  on={isOn}
  smart={mode === 'optical'}
  disabled={!hasPhoto}
  inert={!hasPhoto}
  label={toggleLabel}
  title={opticalDisabledTip ?? toggleLabel}
  tabsTitle={opticalDisabledTip}
  ontoggle={toggleQuick}
>
  {#snippet glyph()}
    <path d="M8 1.8 14.2 8 8 14.2 1.8 8 8 1.8Z" />
    <circle cx="8" cy="8" r="1.5" class="core" />
  {/snippet}
  {#snippet tabs()}
    <TabStrip tabs={modeTabs} active={mode} onselect={selectMode} />
  {/snippet}
  <Slider spec={sliderSpec} variant="develop" />
</MoodDetailTile>
