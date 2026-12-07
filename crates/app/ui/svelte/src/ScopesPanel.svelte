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
  import HistogramControl from './HistogramControl.svelte';
  import ScopeCanvas from './ScopeCanvas.svelte';
  import ScopeTabs from './ScopeTabs.svelte';
  import { HISTOGRAM_VIEWS } from './lib/scopes-settings.js';
  import { dragHeight, loadHeight } from './lib/height-drag.js';
  import { onScopes } from '../../features/manual-edit/scopes.js';
  import { t } from './lib/i18n.js';

  // One instance per sidebar section: `part` picks the histogram or the video
  // scope. Settings and bucket demand are owned by the parent, which sees both.
  // `bare` draws the scope alone: the host owns its tabs and its height.
  let { part, settings, onchange, open = false, bare = false } = $props();
  let readout = $state(null);

  const save = (next) => onchange(next);

  const HISTOGRAM_HEIGHT_KEY = 'redlnx.manualEdit.scopes.histogram.height';
  const HISTOGRAM_MIN_HEIGHT = 48;
  let histogram = $state(null);

  // The histogram keeps its aspect ratio until dragged; the chosen height persists.
  const setHistogramHeight = (height) => histogram?.style.setProperty('--histogram-height', `${height}px`);

  function applyStoredHistogramHeight(node) {
    if (bare) return;
    const stored = loadHeight(HISTOGRAM_HEIGHT_KEY, HISTOGRAM_MIN_HEIGHT);
    if (stored) node.style.setProperty('--histogram-height', `${stored}px`);
  }

  function startHistogramResize(event) {
    const canvas = histogram?.querySelector('.scope-canvas-wrap');
    if (!canvas) return;
    dragHeight(event, {
      key: HISTOGRAM_HEIGHT_KEY,
      start: canvas.getBoundingClientRect().height,
      min: HISTOGRAM_MIN_HEIGHT,
      apply: setHistogramHeight,
    });
  }

  const histogramTabs = $derived(
    HISTOGRAM_VIEWS.map((key) => ({ key, label: t(`manualEdit.scopes.histogramViews.${key}`) })),
  );
  const scopeTabs = $derived(
    ['waveform', 'parade', 'vectorscope'].map((key) => ({
      key,
      label: t(`manualEdit.scopes.${key}`),
    })),
  );

  $effect(() => {
    if (!open) return;
    readout = null;
    return onScopes((next) => { readout = next; });
  });
</script>

<div class="scopes-workspace" class:bare>
  {#if part === 'histogram'}
  <section class="instrument histogram-instrument" bind:this={histogram} use:applyStoredHistogramHeight>
    {#if !bare}
    <div class="instrument-head">
      <div class="histogram-view">
        <ScopeTabs
          tabs={histogramTabs}
          active={settings.histogramView}
          onselect={(histogramView) => save({ ...settings, histogramView })}
        />
      </div>
    </div>
    {/if}
    <HistogramControl>
      <ScopeCanvas
        type="histogram"
        scopes={readout}
        histogramMode={settings.histogramView}
        visible={open}
      />
    </HistogramControl>
    {#if !bare}
    <div
      class="height-handle"
      role="separator"
      aria-orientation="horizontal"
      aria-label={t('manualEdit.scopes.resizeHistogram')}
      onpointerdown={startHistogramResize}
    ></div>
    {/if}
  </section>
  {:else}
  <section class="instrument video-scope">
    {#if !bare}
    <div class="scope-tabs-wrap">
      <ScopeTabs
        tabs={scopeTabs}
        active={settings.scopeType}
        onselect={(scopeType) => save({ ...settings, scopeType })}
      />
    </div>
    {/if}
    <div class="scope-stage">
      <ScopeCanvas
        type={settings.scopeType}
        scopes={readout}
        visible={open}
        skinToneGuide={true}
      />
    </div>
  </section>
  {/if}
</div>

<style>
  .scopes-workspace {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    padding: var(--space-2xs) var(--space-sm);
  }
  .scopes-workspace.bare {
    padding: 0;
  }
  .instrument {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    min-width: 0;
  }
  .scope-tabs-wrap {
    min-width: 0;
    container-type: inline-size;
  }
  .scope-stage {
    position: relative;
  }
  .height-handle {
    height: var(--space-2xs);
    border-bottom: 1px solid var(--border);
    cursor: row-resize;
    touch-action: none;
  }
  .height-handle:hover {
    border-color: var(--primary);
  }
  /* Too narrow for three names: icons only, the name stays in the tooltip. */
  @container (max-width: 18.5rem) {
    .scope-tabs-wrap :global(.scope-tabs span) {
      display: none;
    }
  }
  .instrument-head {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    justify-content: space-between;
    gap: var(--space-2xs);
    min-width: 0;
    color: var(--text);
    font-size: var(--fs-xs);
  }
  .histogram-view {
    min-width: 0;
  }
</style>
