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
  // Right-click picker on the photo (`photo-picker.svelte.js`). Brush: presets
  // and sliders. Mask: join head, mask types seeded at the click, density and
  // feather. Outside press or Escape closes; the press passes through, so the
  // next stroke paints.
  import { untrack } from 'svelte';
  import MaskFamilyList from './MaskFamilyList.svelte';
  import MaskTypeIcon from '../atoms/MaskTypeIcon.svelte';
  import Slider from '../Slider.svelte';
  import { manualEdit, manualEditStore, selectReadable } from '../lib/store-bridge.js';
  import { BRUSH_PRESETS, closePhotoPicker, photoPicker, setPickerMode } from '../lib/photo-picker.svelte.js';
  import {
    brushSpecs, densitySpec, maskActions, maskFeatherSpec, maskUiState, setBrushSetting,
  } from '../lib/mask-ui-state.svelte.js';
  import { retouchSpecs, retouchTool, setRetouchSetting, updateRetouchSetting } from '../lib/retouch-tool-state.svelte.js';
  import { toDisplay } from '../lib/retouch-source.js';
  import { findMask, MASK_COMBINATION_MODES, rootOf } from '../lib/mask-tree.js';
  import { maskData, maskId } from '../lib/masks.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { t } from '../lib/i18n.js';

  const EDGE = 8;
  const uid = $props.id();
  let panel = $state(null);
  let width = $state(0);
  let height = $state(0);
  let viewWidth = $state(0);
  let viewHeight = $state(0);

  const at = $derived(photoPicker.at);
  const tab = $derived(photoPicker.tab);
  // Painting a mask brush, both tabs: the brush and what joins the mask.
  const tabs = $derived(photoPicker.brush === 'mask' && photoPicker.masks);
  const retouch = $derived(photoPicker.brush === 'retouch');
  const masks = $derived($manualEditStore?.adjustments?.masks ?? []);
  const mask = $derived(findMask(masks, maskUiState.activeId));
  const root = $derived(mask ? rootOf(masks, maskUiState.activeId) : null);
  const selected = $derived.by(() => {
    const spot = ($manualEditStore?.adjustments?.spots ?? []).find((entry) => entry.id === retouchTool.activeId);
    return spot && retouchTool.frame ? toDisplay(spot, retouchTool.frame) : spot;
  });
  const current = $derived(selected ?? retouchTool);
  const brushLevers = $derived(retouch
    ? retouchSpecs(current, selected ? !!selected.stroke : true)
    : [...brushSpecs(), ...('density' in maskData(mask) ? [densitySpec(mask)] : [])]);
  const maskLevers = $derived(mask
    ? [...('density' in maskData(mask) ? [densitySpec(mask)] : []), maskFeatherSpec(mask)].filter(Boolean)
    : []);
  // The brush now, in the presets' percent.
  const settings = $derived(retouch
    ? { size: Math.round(current.radius * 1000) / 10, feather: Math.round(current.feather * 100), flow: current.stroke?.flow ?? retouchTool.flow }
    : { size: maskUiState.brushSize, feather: maskUiState.brushFeather, flow: maskUiState.brushFlow });
  const matches = (preset) => ['size', 'feather', 'flow'].every((key) => settings[key] === preset[key]);
  const left = $derived(at ? Math.max(EDGE, Math.min(at.x, viewWidth - width - EDGE)) : 0);
  const top = $derived(at ? Math.max(EDGE, Math.min(at.y, viewHeight - height - EDGE)) : 0);

  function apply(preset) {
    if (!retouch) {
      for (const key of ['size', 'feather', 'flow']) setBrushSetting(key, preset[key]);
      return;
    }
    // A selected correction takes the preset in one undo step; a spot has no flow.
    manualEdit.beginAdjustmentHistoryGesture('spots');
    updateRetouchSetting('radius', preset.size / 100);
    updateRetouchSetting('feather', preset.feather / 100);
    if (selected && !selected.stroke) setRetouchSetting('flow', preset.flow);
    else updateRetouchSetting('flow', preset.flow);
    manualEdit.endAdjustmentHistoryGesture('spots');
  }

  // A type joins the open mask's group with the armed join, or starts a new
  // mask; the point clicked seeds it.
  function choose(type) {
    const point = photoPicker.point;
    const mode = root ? photoPicker.mode : null;
    closePhotoPicker();
    maskActions()?.add(type, mode, maskId(root), point);
  }

  // Another photo closes it; the slice changes only then, not with every
  // update of the edit.
  const photoSlice = selectReadable((state) => state?.photoPath ?? '');
  $effect(() => {
    $photoSlice;
    untrack(closePhotoPicker);
  });

  $effect(() => {
    if (!at) return;
    const down = (event) => {
      if (!panel?.contains(event.target)) closePhotoPicker();
    };
    document.addEventListener('pointerdown', down, true);
    const offDismiss = registerShortcutHandler('global.dismiss', { when: () => !!photoPicker.at, run: () => closePhotoPicker() });
    return () => {
      document.removeEventListener('pointerdown', down, true);
      offDismiss();
    };
  });
</script>

<svelte:window bind:innerWidth={viewWidth} bind:innerHeight={viewHeight} />

{#if at}
  <div
    class="photo-picker"
    bind:this={panel}
    bind:offsetWidth={width}
    bind:offsetHeight={height}
    style:--picker-x={`${left}px`}
    style:--picker-y={`${top}px`}
    role="dialog"
    tabindex="-1"
    aria-label={t(`manualEdit.photoPicker.${tab}`)}
    oncontextmenu={(event) => event.preventDefault()}
  >
    <!-- The head says what the picker does: its tabs, then the join armed for
         the open mask, or that a new mask starts. -->
    {#if tabs || tab === 'mask'}
      <div class="head">
        {#if tabs}
          <div class="pills" role="tablist">
            {#each ['brush', 'mask'] as id (id)}
              <button type="button" class="pill" class:on={tab === id} role="tab" aria-selected={tab === id}
                onclick={() => { photoPicker.tab = id; }}>
                <MaskTypeIcon type={id === 'brush' ? 'Brush' : 'Subject'} />{t(`manualEdit.photoPicker.${id}`)}
              </button>
            {/each}
          </div>
        {/if}
        {#if tab === 'mask' && root}
          <div class="pills" role="radiogroup" aria-label={t('manualEdit.masks.combinationMode')}>
            {#each MASK_COMBINATION_MODES as mode (mode)}
              <button type="button" class="pill" class:on={photoPicker.mode === mode} role="radio" aria-checked={photoPicker.mode === mode}
                onclick={() => setPickerMode(mode)}>
                <svg viewBox="0 0 16 16" aria-hidden="true">
                  {#if mode === 'Intersect'}
                    <circle cx="6" cy="8" r="4" /><circle cx="10" cy="8" r="4" /><path class="filled" d="M8 4.54A4 4 0 0 1 8 11.46A4 4 0 0 1 8 4.54Z" />
                  {:else}
                    <path d={mode === 'Subtract' ? 'M3 8h10' : 'M8 3v10M3 8h10'} />
                  {/if}
                </svg>{t(`manualEdit.masks.modes.${mode}`)}
              </button>
            {/each}
          </div>
        {:else if tab === 'mask'}
          <span class="title">{t('manualEdit.photoPicker.newMask')}</span>
        {/if}
      </div>
    {/if}
    <div class="body">
    {#if tab === 'brush'}
      <!-- Each preset drawn as its tip: its size, its softness, its flow. -->
      <div class="tips" role="group" aria-label={t('manualEdit.photoPicker.presets')}>
        {#each BRUSH_PRESETS as preset (preset.id)}
          <button type="button" class="tip" class:on={matches(preset)} aria-pressed={matches(preset)} onclick={() => apply(preset)}>
            <svg viewBox="0 0 32 32" aria-hidden="true">
              <defs>
                <radialGradient id={`${uid}-${preset.id}`}>
                  <stop offset={1 - preset.feather / 100} stop-color="currentColor" />
                  <stop offset="1" stop-color="currentColor" stop-opacity="0" />
                </radialGradient>
              </defs>
              <circle cx="16" cy="16" r={Math.min(14, 3 + preset.size * 0.75)} fill={`url(#${uid}-${preset.id})`}
                opacity={0.3 + 0.7 * preset.flow / 100} />
            </svg>
            <span>{t(`manualEdit.photoPicker.${preset.id}`)}</span>
          </button>
        {/each}
      </div>
      <div class="levers">
        {#each brushLevers as spec (spec.labelKey)}
          <Slider {spec} variant="develop" />
        {/each}
      </div>
    {:else}
      <div class="types" role="menu" aria-label={t('manualEdit.photoPicker.mask')}>
        <MaskFamilyList onpick={choose} />
      </div>
      {#if maskLevers.length}
        <div class="levers">
          {#each maskLevers as spec (spec.labelKey)}
            <Slider {spec} variant="develop" />
          {/each}
        </div>
      {/if}
    {/if}
    </div>
  </div>
{/if}

<style>
  .photo-picker {
    position: fixed;
    z-index: var(--z-float);
    left: var(--picker-x);
    top: var(--picker-y);
    display: grid;
    width: calc(var(--space-xl) * 7.5);
    overflow: hidden;
    background: var(--bg-elevated);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    box-shadow: var(--tooltip-shadow);
  }
  .photo-picker:focus { outline: none; }
  /* Lighter than the panel, so what the picker is about to do reads first. */
  .head {
    display: grid;
    gap: var(--space-2xs);
    padding: var(--space-xs);
    background: color-mix(in srgb, var(--bg-elevated) 88%, var(--text));
    border-bottom: 1px solid var(--border-light);
  }
  .title {
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--text-bright);
    font: 600 var(--fs-2xs) / 1.3 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }
  .body { display: grid; gap: var(--space-xs); padding: var(--space-xs); }
  /* The mask bar's pills: a tinted fill marks the one chosen. */
  .pills {
    display: grid;
    grid-auto-columns: minmax(0, 1fr);
    grid-auto-flow: column;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    background: var(--bg-elevated);
    border-radius: var(--radius-pill);
  }
  .pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2xs);
    min-width: 0;
    height: var(--space-lg);
    padding: 0 var(--space-2xs);
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: var(--radius-pill);
    font: 600 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
  }
  .pill svg { width: var(--space-sm); height: var(--space-sm); flex: none; fill: none; stroke: currentColor; stroke-width: 1.5; stroke-linecap: round; }
  .pill .filled { fill: currentColor; stroke: none; }
  .pill :global(.mask-type-icon) { width: var(--space-sm); height: var(--space-sm); flex: none; }
  .pill:hover, .pill:focus-visible, .tip:hover, .tip:focus-visible { color: var(--text-bright); outline: none; }
  .pill.on, .tip.on { color: var(--primary); background: var(--primary-bg); }
  .tips { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: var(--space-3xs); }
  .tip {
    display: grid;
    justify-items: center;
    gap: var(--space-3xs);
    min-width: 0;
    padding: var(--space-2xs) var(--space-3xs);
    color: var(--text-muted);
    background: transparent;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    cursor: pointer;
  }
  .tip.on { border-color: var(--primary); }
  .tip svg { width: var(--space-xl); height: var(--space-xl); color: var(--text-bright); }
  .tip span {
    max-width: 100%;
    overflow: hidden;
    font: 600 var(--fs-3xs) / 1.2 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .levers { display: grid; padding-top: var(--space-2xs); border-top: 1px solid var(--border); }
  .types { display: grid; gap: var(--space-3xs); }
  /* The add-mask list, two to a row so the picker stays short. */
  .types :global(.mask-family-types) { grid-template-columns: repeat(2, minmax(0, 1fr)); }
</style>
