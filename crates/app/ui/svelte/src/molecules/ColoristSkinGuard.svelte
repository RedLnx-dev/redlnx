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
  // Unipolar Skin guard strength (0..100%) paired with a Protect / Only skin
  // mode toggle, mapped onto the signed `colorist.skin` (-100..+100) setting.
  import Slider from '../Slider.svelte';
  import { manualEdit, selectReadable } from '../lib/store-bridge.js';
  import { hasSkinGuardTarget } from '../lib/colorist-specs.js';
  import { t } from '../lib/i18n.js';

  const slice = selectReadable(
    (state) => ({
      raw: Number(state?.adjustments?.colorist?.skin ?? 0) || 0,
      photo: state?.photoPath ?? null,
      hasTarget: hasSkinGuardTarget(state?.adjustments),
    }),
    (a, b) => a.raw === b.raw && a.photo === b.photo && a.hasTarget === b.hasTarget,
  );

  let mode = $state('protect');
  let lastPhoto;
  $effect(() => {
    const { raw, photo } = $slice;
    if (photo !== lastPhoto) {
      lastPhoto = photo;
      mode = raw < 0 ? 'only' : 'protect';
      return;
    }
    if (raw < 0) mode = 'only';
    else if (raw > 0) mode = 'protect';
  });

  // Stay interactive when non-zero so the user can always clear a saved value.
  const isInert = $derived(!$slice.hasTarget && $slice.raw === 0);

  const sliderSpec = {
    path: 'colorist.skin',
    read: (state) => Math.abs(Number(state?.adjustments?.colorist?.skin ?? 0) || 0),
    commit: (value, store, meta = null) => {
      const magnitude = Math.max(0, Math.min(100, Math.abs(Number(value) || 0)));
      const signed = magnitude === 0 ? 0 : mode === 'only' ? -magnitude : magnitude;
      store.setAdjustmentsPaths([['colorist.skin', signed]], 'colorist.skin', meta);
    },
    labelKey: 'manualEdit.colorist.skin',
    min: 0,
    max: 100,
    step: 1,
    defaultValue: 0,
    float: true,
    suffix: '%',
    rangeRamp: 'var(--hsl-track-saturation-orange)',
  };

  function selectMode(next) {
    if (mode === next) return;
    mode = next;
    const magnitude = Math.abs($slice.raw);
    if (magnitude > 0) {
      const signed = next === 'only' ? -magnitude : magnitude;
      manualEdit.setAdjustmentsPaths([['colorist.skin', signed]], 'colorist.skin');
    }
  }
</script>

<div class="skin-guard" class:is-inert={isInert} inert={isInert}>
  <Slider spec={sliderSpec} variant="develop" />
  <div class="skin-guard-mode" role="radiogroup" aria-label={t('manualEdit.colorist.skin')}>
    <button
      type="button"
      role="radio"
      class:is-on={mode === 'protect'}
      aria-checked={mode === 'protect'}
      onclick={() => selectMode('protect')}
    >{t('manualEdit.colorist.skinProtect')}</button>
    <button
      type="button"
      role="radio"
      class:is-on={mode === 'only'}
      aria-checked={mode === 'only'}
      onclick={() => selectMode('only')}
    >{t('manualEdit.colorist.skinOnly')}</button>
  </div>
</div>

<style>
  .skin-guard {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    min-width: 0;
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .skin-guard.is-inert {
    opacity: 0.35;
  }
  .skin-guard-mode {
    display: inline-grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    align-self: end;
    padding: var(--space-3xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--bg-input);
  }
  .skin-guard-mode button {
    padding: var(--space-3xs) var(--space-xs);
    border: 0;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: var(--fs-2xs);
    font-weight: 600;
    line-height: 1;
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background var(--dur-fast) var(--ease-hover);
  }
  .skin-guard-mode button:hover {
    color: var(--text);
  }
  .skin-guard-mode button.is-on {
    background: var(--bg-elevated);
    color: var(--text-bright);
  }
  .skin-guard-mode button:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
</style>
