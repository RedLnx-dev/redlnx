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
  import { untrack } from 'svelte';
  import Slider from '../Slider.svelte';
  import Subsection from '../Subsection.svelte';
  import StateMark from '../atoms/StateMark.svelte';
  import DepthFocusBand from './DepthFocusBand.svelte';
  import { ICONS } from '../../icons.js';
  import { ACTIVE, IDLE, OFF, STATE_LABEL } from '../lib/effects-state.js';
  import { manualEdit, manualEditStore } from '../lib/store-bridge.js';
  import { prepareDepthMap } from '../../features/manual-edit/api.js';
  import { t } from '../lib/i18n.js';

  // Incremented by the host accordion on a user open gesture so opening Lens Blur
  // turns it on immediately instead of revealing a lone OFF row.
  let { autoEnableToken = 0 } = $props();

  const AMOUNT = {
    path: 'lens_blur.blur_amount',
    labelKey: 'manualEdit.lensBlur.amount',
    min: 0,
    max: 100,
    step: 1,
    defaultValue: 0,
  };
  const HIGHLIGHTS = [
    {
      path: 'lens_blur.highlights_threshold',
      labelKey: 'manualEdit.lensBlur.highlightsThreshold',
      min: 0,
      max: 100,
      step: 1,
      defaultValue: 0,
    },
    {
      path: 'lens_blur.highlights_boost',
      labelKey: 'manualEdit.lensBlur.highlightsBoost',
      min: 0,
      max: 100,
      step: 1,
      defaultValue: 0,
    },
  ];
  // Diaphragm blades; 0 is the round aperture. The render takes 3..12.
  const APERTURES = [0, 5, 6, 7];

  const settings = $derived($manualEditStore?.adjustments?.lens_blur ?? null);
  const blurState = $derived(!settings?.enabled ? OFF : Number(settings.blur_amount) > 0 ? ACTIVE : IDLE);
  const depthOn = $derived(settings?.depth_focus != null);
  const blades = $derived(APERTURES.includes(settings?.bokeh_shape) ? settings.bokeh_shape : 0);
  let notice = $state('');
  let busy = $state(false);
  const near = $derived(Math.round(Math.max(0, (settings?.depth_focus ?? 0.25) - (settings?.depth_focus_width ?? 0) / 2) * 100));
  const far = $derived(Math.round(Math.min(1, (settings?.depth_focus ?? 0.25) + (settings?.depth_focus_width ?? 0) / 2) * 100));

  function setRange(lower, upper) {
    manualEdit.setAdjustmentsPath('lens_blur', { ...settings, depth_focus: (lower + upper) / 200, depth_focus_width: (upper - lower) / 100 });
  }

  async function useDepth(enabled) {
    if (busy) return;
    if (!enabled) { manualEdit.setAdjustmentsPath('lens_blur.depth_focus', null); return; }
    const photoPath = $manualEditStore?.photoPath;
    busy = true;
    notice = t('manualEdit.masks.depthWorking');
    try {
      const result = await prepareDepthMap();
      if (photoPath !== $manualEditStore?.photoPath || result.photoPath !== photoPath || !settings) return;
      setRange(15, 35);
      notice = result.provider === 'CPU' ? t('manualEdit.masks.depthCpu') : '';
    } catch (error) { if (photoPath === $manualEditStore?.photoPath) notice = String(error); }
    finally { busy = false; }
  }

  function add() {
    manualEdit.setAdjustmentsPath('lens_blur', {
      enabled: true,
      blur_amount: 50,
      bokeh_shape: 0,
      bokeh_shape_detail: 0,
      highlights_threshold: 0,
      highlights_boost: 0,
      cat_eye_amount: 0,
      cat_eye_scale: 0,
      bokeh_aspect: 0,
      bokeh_rotation: 0,
      spherical_aberration: 0,
    });
    void useDepth(true);
  }

  function remove() {
    manualEdit.setAdjustmentsPath('lens_blur', null);
  }

  let handledOpenToken = untrack(() => autoEnableToken);
  $effect(() => {
    const token = autoEnableToken;
    if (token <= handledOpenToken) return;
    handledOpenToken = token;
    untrack(() => {
      const current = manualEdit.getState()?.adjustments?.lens_blur ?? null;
      if (!manualEdit.getState()?.adjustments) return;
      if (!current) add();
      else if (!current.enabled) manualEdit.setAdjustmentsPath('lens_blur.enabled', true);
    });
  });

  function setAperture(count) {
    manualEdit.setAdjustmentsPath('lens_blur.bokeh_shape', count);
  }

  function aperturePoints(count) {
    return Array.from({ length: count }, (_, k) => {
      const angle = -Math.PI / 2 + (k * 2 * Math.PI) / count;
      return `${(12 + 9 * Math.cos(angle)).toFixed(2)},${(12 + 9 * Math.sin(angle)).toFixed(2)}`;
    }).join(' ');
  }

</script>

<!-- Same heading vocabulary as Effects: the state mark is the on/off switch. -->
{#snippet stateSwitch(labelKey, state, onclick, disabled = false)}
  <button
    type="button"
    class="lens-blur-switch"
    aria-pressed={state !== OFF}
    aria-label={`${t(labelKey)} — ${t(STATE_LABEL[state])}`}
    {disabled}
    {onclick}
  >
    <StateMark {state}>{t(STATE_LABEL[state])}</StateMark>
  </button>
{/snippet}

<div class="lens-blur">
  <Subsection labelKey="manualEdit.lensBlur.blur">
    {#snippet trailing()}
      <span class="lens-blur-trailing">
        {#if settings}
          <button type="button" class="lens-blur-reset" title={t('manualEdit.lensBlur.remove')} aria-label={t('manualEdit.lensBlur.remove')} onclick={remove}>
            {@html ICONS.refresh(12)}
          </button>
        {/if}
        {@render stateSwitch('manualEdit.lensBlur.blur', blurState, () => (settings ? manualEdit.setAdjustmentsPath('lens_blur.enabled', !settings.enabled) : add()))}
      </span>
    {/snippet}
  </Subsection>
  {#if settings}
    <div class="lens-blur-controls" class:inactive={!settings.enabled} inert={!settings.enabled}>
      <Slider spec={AMOUNT} variant="develop" />
      <Subsection labelKey="manualEdit.lensBlur.useDepth">
        {#snippet trailing()}
          {@render stateSwitch('manualEdit.lensBlur.useDepth', depthOn ? ACTIVE : OFF, () => useDepth(!depthOn), busy)}
        {/snippet}
      </Subsection>
      {#if depthOn}
        <DepthFocusBand labelKey="manualEdit.lensBlur.focus" lower={near} upper={far}
          dragFamily="lens_blur" disabled={!settings.enabled} onchange={setRange} />
        <Subsection labelKey="manualEdit.lensBlur.aperture" />
        <div class="lens-blur-apertures" role="group" aria-label={t('manualEdit.lensBlur.aperture')}>
          {#each APERTURES as count (count)}
            {@const label = count ? t('manualEdit.lensBlur.apertureBlades', { count }) : t('manualEdit.lensBlur.apertureRound')}
            <button type="button" class="lens-blur-aperture" class:is-active={blades === count} aria-pressed={blades === count} aria-label={label} onclick={() => setAperture(count)}>
              <svg viewBox="0 0 24 24" aria-hidden="true">
                {#if count}<polygon points={aperturePoints(count)} />{:else}<circle cx="12" cy="12" r="8.4" />{/if}
              </svg>
            </button>
          {/each}
        </div>
      {/if}
      {#if notice}<div class="lens-blur-notice" role="status">{notice}</div>{/if}
      <Subsection labelKey="manualEdit.lensBlur.highlights" />
      {#each HIGHLIGHTS as spec (spec.path)}<Slider {spec} variant="develop" />{/each}
    </div>
  {/if}
</div>

<style>
  .lens-blur, .lens-blur-controls {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
  }
  .lens-blur { padding: var(--space-2xs) var(--space-sm) var(--space-xs); }
  .lens-blur-trailing {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
  }
  .lens-blur-switch,
  .lens-blur-reset {
    display: inline-grid;
    place-items: center;
    padding: 0;
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    cursor: pointer;
  }
  .lens-blur-reset:hover { color: var(--text-bright); }
  .lens-blur-switch:disabled { cursor: progress; opacity: 0.55; }
  .lens-blur-switch:focus-visible,
  .lens-blur-reset:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .lens-blur-apertures {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: var(--space-2xs);
    padding: var(--space-3xs);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .lens-blur-aperture {
    display: grid;
    place-items: center;
    padding: var(--space-2xs) 0;
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease-hover), background var(--dur-fast) var(--ease-hover);
  }
  .lens-blur-aperture svg {
    width: var(--space-lg);
    height: var(--space-lg);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linejoin: round;
  }
  .lens-blur-aperture:hover, .lens-blur-aperture:focus-visible {
    color: var(--text-bright);
    background: var(--bg-subtle);
  }
  .lens-blur-aperture:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .lens-blur-aperture.is-active {
    color: var(--primary);
    background: var(--primary-bg);
  }
  .inactive { opacity: 0.45; }
  .lens-blur-notice { color: var(--text-muted); font-size: var(--fs-xs); }
</style>
