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
  import Button from '../atoms/Button.svelte';
  import { manualEdit, manualEditStore } from '../lib/store-bridge.js';
  import { setCropMode } from '../lib/crop-mode.svelte.js';
  import {
    clearGuidedLines,
    geometryUiState,
    setGeometryMode,
  } from '../lib/geometry-ui-state.svelte.js';
  import { invoke } from '../../core/tauri.js';
  import { showToast } from '../../shared/toast.js';
  import { t } from '../lib/i18n.js';

  const MODES = [
    { id: 'Auto', labelKey: 'manualEdit.geometry.auto' },
    { id: 'Level', labelKey: 'manualEdit.geometry.level' },
    { id: 'Vertical', labelKey: 'manualEdit.geometry.vertical' },
    { id: 'Full', labelKey: 'manualEdit.geometry.full' },
    { id: 'Guided', labelKey: 'manualEdit.geometry.guided' },
  ];

  let solving = $state(false);
  // The last automatic result: its label shows while the photo still carries
  // exactly the transform it wrote.
  let lastResult = $state.raw(null);
  let lastPhotoPath;
  $effect(() => {
    const photoPath = $manualEditStore?.photoPath;
    if (lastPhotoPath === photoPath) return;
    lastPhotoPath = photoPath;
    setGeometryMode(null);
    lastResult = null;
    clearGuidedLines();
  });
  const guidedCount = $derived(geometryUiState.guidedLines.length);
  const transform = $derived($manualEditStore?.adjustments?.transform);
  const activeMode = $derived(
    geometryUiState.mode === 'Guided'
      ? 'Guided'
      : MODES.find((mode) => mode.id === transform?.upright_mode)?.id ?? null,
  );
  const estimatorStatus = $derived(
    lastResult && lastResult.transform === transform ? lastResult.text : null,
  );

  async function selectMode(mode) {
    setCropMode(false);
    setGeometryMode(mode);
    if (mode === 'Guided') return;
    const adjustments = manualEdit.getState().adjustments;
    if (!adjustments?.transform) return;
    solving = true;
    try {
      const result = await invoke('upright_auto', {
        mode,
        settings: adjustments.transform,
      });
      manualEdit.setAdjustmentsPath('transform', result.transform, { glide: true });
      const provider = result.provider;
      lastResult = {
        transform: result.transform,
        text: result.engine === 'linesGeoCalib'
          ? t('manualEdit.geometry.estimatorLinesGeoCalib', { provider })
          : result.engine === 'geocalib'
            ? t('manualEdit.geometry.estimatorGeoCalib', { provider })
            : result.engine === 'lines'
              ? t('manualEdit.geometry.estimatorLines')
              : t('manualEdit.geometry.autoAsShot'),
      };
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      solving = false;
    }
  }

  function keydown(event) {
    if (geometryUiState.mode !== 'Guided' || event.defaultPrevented) return;
    if (
      event.target instanceof Element &&
      event.target.closest('input, textarea, select, button, [contenteditable="true"]')
    ) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      clearGuidedLines();
    } else if (event.key === 'Enter' && guidedCount >= 2 && !geometryUiState.fitting) {
      event.preventDefault();
      void fitGuided();
    }
  }

  async function fitGuided() {
    const adjustments = manualEdit.getState().adjustments;
    if (!adjustments?.transform || guidedCount < 2) {
      showToast(t('manualEdit.geometry.guidedNeedLines'), 'warning');
      return;
    }
    geometryUiState.fitting = true;
    try {
      const transform = await invoke('upright_guided', {
        lines: geometryUiState.guidedLines,
        settings: adjustments.transform,
      });
      manualEdit.setAdjustmentsPath('transform', transform, { glide: true });
      showToast(t('manualEdit.geometry.guidedApplied'), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      geometryUiState.fitting = false;
    }
  }
</script>

<svelte:window onkeydown={keydown} />

<section class="upright-controls" aria-label={t('manualEdit.geometry.upright')}>
  <div class="upright-mode-row">
    {#each MODES as mode (mode.id)}
      <Button
        block
        size="sm"
        variant={activeMode === mode.id ? 'primary' : 'ghost'}
        disabled={solving || geometryUiState.fitting}
        aria-pressed={activeMode === mode.id}
        onclick={() => selectMode(mode.id)}
      >
        <span class="upright-mode-content">
          {#if mode.id === 'Auto'}
            <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M9 2v3M9 13v3M2 9h3M13 9h3M4 4l2 2M12 12l2 2M14 4l-2 2M6 12l-2 2" /><circle cx="9" cy="9" r="3" /></svg>
          {:else if mode.id === 'Level'}
            <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M2 9h14M5 6v6M13 6v6" /></svg>
          {:else if mode.id === 'Vertical'}
            <svg viewBox="0 0 18 18" aria-hidden="true"><path d="m5 15 2-12M13 15 11 3M3 15h12" /></svg>
          {:else if mode.id === 'Full'}
            <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M4 4h10v10H4zM2 9h14M9 2v14" /></svg>
          {:else}
            <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M3 14 8 4M10 14l5-10" /><circle cx="3" cy="14" r="1" /><circle cx="8" cy="4" r="1" /><circle cx="10" cy="14" r="1" /><circle cx="15" cy="4" r="1" /></svg>
          {/if}
          <span>{t(mode.labelKey)}</span>
        </span>
      </Button>
    {/each}
  </div>
  {#if estimatorStatus}
    <span class="estimator-status">{estimatorStatus}</span>
  {/if}
  {#if geometryUiState.mode === 'Guided'}
    <div class="guided-toolbar">
      <span>{t('manualEdit.geometry.guidedLineCount', { count: guidedCount })}</span>
      <Button size="sm" disabled={guidedCount < 2 || geometryUiState.fitting} onclick={fitGuided}>
        {geometryUiState.fitting ? t('common.working') : t('manualEdit.geometry.guidedFit')}
      </Button>
      <Button size="sm" variant="ghost" disabled={guidedCount === 0} onclick={clearGuidedLines}>
        {t('manualEdit.geometry.guidedClear')}
      </Button>
      <span class="guided-hint">{t('manualEdit.geometry.guidedHint')}</span>
    </div>
  {/if}
</section>

<style>
  .upright-controls {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
  }
  .upright-mode-row {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 0;
    padding: var(--space-3xs);
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    background: var(--bg-input);
  }
  .upright-mode-row :global(.kit-btn) {
    --kit-corners: none;
    position: relative;
    min-height: calc(var(--space-xl) * 1.65);
    padding: var(--space-2xs) var(--space-3xs);
    border: 0;
    border-radius: 0;
    color: var(--text-muted);
    background: transparent;
  }
  .upright-mode-row :global(.kit-btn:not(:disabled):hover) {
    color: var(--text-bright);
    background: var(--bg-subtle);
  }
  .upright-mode-row :global(.kit-btn.primary),
  .upright-mode-row :global(.kit-btn.primary:not(:disabled):hover) {
    color: var(--primary);
    background: var(--primary-bg);
    box-shadow: inset 0 -2px var(--primary);
  }
  .upright-mode-content {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .upright-mode-content svg {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .guided-toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  .estimator-status {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  .guided-toolbar > :global(button:first-of-type) {
    margin-left: auto;
  }
  .guided-hint {
    flex-basis: 100%;
  }
</style>
