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
  import Checkbox from '../atoms/Checkbox.svelte';
  import { coreStore, writeSettings } from '../lib/settings-bridge.js';
  import {
    A11Y_SCALE_STEPS,
    applyA11yDom,
    applyUiScale,
    clampA11yScale,
    currentA11yDom,
  } from '../../features/a11y.js';
  import { t } from '../lib/i18n.js';

  let { open = false, variant = 'popover', onclose } = $props();

  let contrastHigh = $state(currentA11yDom().contrastHigh);
  let colorblind = $state(currentA11yDom().colorblind);
  let scale = $state(clampA11yScale($coreStore.settings?.a11yUiScale));
  let root = $state(null);

  $effect(() => {
    if (!open) return;
    const dom = currentA11yDom();
    contrastHigh = dom.contrastHigh;
    colorblind = dom.colorblind;
    scale = clampA11yScale($coreStore.settings?.a11yUiScale);
    if (variant === 'inline') return;
    const onDown = (event) => {
      if (root && !root.contains(event.target)) onclose?.();
    };
    const onKey = (event) => {
      if (event.key === 'Escape') onclose?.();
    };
    document.addEventListener('pointerdown', onDown, true);
    document.addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('pointerdown', onDown, true);
      document.removeEventListener('keydown', onKey, true);
    };
  });

  function persist(patch) {
    writeSettings(patch).catch((err) => console.warn('[a11y] settings save failed', err));
  }

  function setContrast(on) {
    contrastHigh = on;
    applyA11yDom({ contrastHigh, colorblind });
    persist({ a11yContrastHigh: on });
  }

  function setColorblind(on) {
    colorblind = on;
    applyA11yDom({ contrastHigh, colorblind });
    persist({ a11yColorblind: on });
  }

  async function stepScale(delta) {
    const index = A11Y_SCALE_STEPS.indexOf(scale);
    const next =
      A11Y_SCALE_STEPS[Math.max(0, Math.min(A11Y_SCALE_STEPS.length - 1, index + delta))];
    if (next === scale) return;
    scale = next;
    try {
      await applyUiScale(next);
    } catch (err) {
      console.warn('[a11y] zoom failed', err);
    }
    persist({ a11yUiScale: next });
  }

  async function resetScale() {
    if (scale === 100) return;
    scale = 100;
    try {
      await applyUiScale(100);
    } catch (err) {
      console.warn('[a11y] zoom failed', err);
    }
    persist({ a11yUiScale: 100 });
  }
</script>

{#if open}
  <div class="a11y-panel" class:inline={variant === 'inline'} bind:this={root} role={variant === 'inline' ? 'group' : 'dialog'} aria-label={t('a11y.title')}>
    <p class="a11y-title">{t('a11y.title')}</p>

    {#if variant === 'inline'}
      <!-- In Settings the rows follow the page's own: name left, control right. -->
      <div class="a11y-row">
        <b>{t('a11y.highContrast')}</b>
        <Checkbox checked={contrastHigh} ariaLabel={t('a11y.highContrast')} onchange={(event) => setContrast(event.currentTarget.checked)} />
      </div>
      <div class="a11y-row">
        <b>{t('a11y.uiScale')}</b>
        <div class="a11y-scale">{@render scaleControls()}</div>
      </div>
      <div class="a11y-row">
        <span><b>{t('a11y.colorblind')}</b><small>{t('a11y.colorblindHint')}</small></span>
        <Checkbox checked={colorblind} ariaLabel={t('a11y.colorblind')} onchange={(event) => setColorblind(event.currentTarget.checked)} />
      </div>
    {:else}
    <Checkbox
      checked={contrastHigh}
      label={t('a11y.highContrast')}
      onchange={(event) => setContrast(event.currentTarget.checked)}
    />

    <div class="a11y-scale">
      <span class="a11y-label">{t('a11y.uiScale')}</span>
      {@render scaleControls()}
    </div>

    <Checkbox
      checked={colorblind}
      label={t('a11y.colorblind')}
      onchange={(event) => setColorblind(event.currentTarget.checked)}
    />
    <p class="a11y-hint">{t('a11y.colorblindHint')}</p>
    {/if}
  </div>
{/if}

{#snippet scaleControls()}
  <Button
    variant="ghost"
    size="sm"
    disabled={scale === A11Y_SCALE_STEPS[0]}
    aria-label={t('a11y.scaleDown')}
    onclick={() => stepScale(-1)}
  >−</Button>
  <span class="a11y-scale-value">{scale}%</span>
  <Button
    variant="ghost"
    size="sm"
    disabled={scale === A11Y_SCALE_STEPS[A11Y_SCALE_STEPS.length - 1]}
    aria-label={t('a11y.scaleUp')}
    onclick={() => stepScale(1)}
  >+</Button>
  <Button variant="ghost" size="sm" disabled={scale === 100} onclick={resetScale}>
    {t('a11y.scaleReset')}
  </Button>
{/snippet}

<style>
  .a11y-panel {
    position: absolute;
    right: var(--space-sm);
    bottom: 100%;
    z-index: 60;
    display: grid;
    gap: var(--space-2xs);
    min-width: calc(var(--space-xl) * 7);
    margin-bottom: var(--space-3xs);
    padding: var(--space-sm);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--tooltip-shadow);
  }

  .a11y-title {
    margin: 0 0 var(--space-3xs);
    color: var(--text-bright);
    font: 700 var(--fs-xs) var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }
  .a11y-panel.inline {
    position: static;
    z-index: auto;
    min-width: 0;
    gap: var(--space-sm);
    margin: 0;
    padding: 0;
    border: 0;
    background: transparent;
    box-shadow: none;
  }

  .a11y-scale {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
  }

  .inline {
    gap: 0;
  }
  .inline .a11y-title {
    margin-bottom: var(--space-2xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    letter-spacing: var(--track-caps);
  }
  .a11y-row {
    display: grid;
    grid-template-columns: minmax(min-content, 1fr) auto;
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-sm) 0;
    border-top: 1px solid var(--border);
  }
  .a11y-row b {
    display: block;
    color: var(--text-bright);
    font-size: var(--fs-sm);
  }
  .a11y-row small {
    display: block;
    margin-top: var(--space-3xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .a11y-label {
    flex: 1;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .a11y-scale-value {
    min-width: calc(var(--space-xl) * 1.2);
    color: var(--text);
    font-size: var(--fs-xs);
    font-variant-numeric: tabular-nums;
    text-align: center;
  }

  .a11y-hint {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    line-height: 1.4;
  }
</style>
