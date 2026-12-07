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
  // On-photo mask bar: the active mask's selection strip, overlay eye and
  // tint, join mode, area click and density. Draggable; remembers its position.
  import Slider from './Slider.svelte';
  import FacePartControls from './FacePartControls.svelte';
  import LandscapeRegions from './molecules/LandscapeRegions.svelte';
  import MaskRangeControls from './molecules/MaskRangeControls.svelte';
  import DepthFocusBand from './molecules/DepthFocusBand.svelte';
  import { selectReadable } from './lib/store-bridge.js';
  import { isLandscapeMask, MASK_FAMILIES, maskData, maskId, maskKind, maskType, OVERLAY_MASK_TYPES } from './lib/masks.js';
  import { findMask, MASK_COMBINATION_MODES, rootOf, updateMaskList } from './lib/mask-tree.js';
  import {
    brushSpecs, densitySpec, maskActions, maskFeatherSpec, maskUiState, OVERLAY_COLORS, requestBrushUndo, setBrushErase, setClickSelect, setMaskOverlay,
    setOverlayColor, setToolbarOffset,
  } from './lib/mask-ui-state.svelte.js';
  import { openContextMenu } from './lib/context-menu.svelte.js';
  import { formatShortcut, keyboardCaptured, listActions, registerShortcutHandler, subscribeShortcuts } from './lib/shortcut-bridge.js';
  import { claimMaskPicker, openPhotoPicker } from './lib/photo-picker.svelte.js';
  import { holdEdit } from './lib/hold-edit.svelte.js';
  import { maskTypeGlyph } from './lib/mask-context-menu.js';
  import { t } from './lib/i18n.js';

  let { modeActive = false } = $props();

  const masksSlice = selectReadable((state) => state?.adjustments?.masks);
  const masks = $derived($masksSlice ?? []);
  const active = $derived(findMask(masks, maskUiState.activeId));
  const root = $derived(active ? rootOf(masks, maskUiState.activeId) : null);
  const type = $derived(maskType(active));
  const kind = $derived(maskKind(active));
  const data = $derived(maskData(active));
  const shown = $derived(modeActive && !!active);
  const canOverlay = $derived(OVERLAY_MASK_TYPES.has(type));
  const overlayOn = $derived(maskUiState.overlay || maskUiState.overlayHold);
  const picking = $derived(maskUiState.clickSelect);
  // The strip: who or what the smart mask selects.
  const strip = $derived(
    type === 'Subject' && (kind !== 'Object' || data.people_options?.person_index != null) ? 'people'
      : isLandscapeMask(active) ? 'regions'
        : type === 'Brush' ? 'brush'
          : kind === 'LuminanceRange' ? 'luminance'
            : type === 'DepthRange' ? 'depth'
              : '',
  );
  function clickArea() {
    if (picking) {
      setClickSelect(false);
      return;
    }
    // The click redraws a Subject's own area; any other mask gets a new one.
    setClickSelect(true, type === 'Subject' ? maskId(active) : '');
  }

  /// What joins the mask, opened above the join's button: an area clicked on
  /// the photo, or a new mask of any type.
  function openJoin(event, mode) {
    const box = event.currentTarget.getBoundingClientRect();
    const point = { clientX: box.left, clientY: box.top, preventDefault() {}, stopPropagation() {} };
    const entry = (id, label, onselect) => ({ id, label, onselect, glyph: maskTypeGlyph(id) });
    openContextMenu(point, [
      [entry('Click', t('manualEdit.masks.clickSelect.pick'), () => setClickSelect(true, '', mode))],
      ...MASK_FAMILIES.map((family) => family.types.map((next) =>
        entry(next, t(`manualEdit.masks.types.${next}`), () => maskActions()?.add(next, mode, maskId(root))))),
    ]);
  }

  const maskDensity = $derived(densitySpec(active));
  const maskFeather = $derived(maskFeatherSpec(active));

  // In Masks the right click opens the mask picker; its join shortcuts open it
  // with the join armed, at the pointer (a key binding has no position of its own).
  $effect(() => {
    if (!modeActive) return;
    const release = claimMaskPicker();
    const off = MASK_COMBINATION_MODES.map((mode) => registerShortcutHandler(`develop.mask${mode}`, {
      when: () => !keyboardCaptured(),
      run: (event) => openPhotoPicker(event?.type === 'pointerdown' ? event
        : { clientX: holdEdit.pointer.x, clientY: holdEdit.pointer.y }, mode),
    }));
    return () => {
      release();
      off.forEach((unregister) => unregister());
    };
  });

  // Brush controls; their painting shortcuts are in the tooltips.
  let brushKeys = $state([]);
  $effect(() => subscribeShortcuts(() => {
    brushKeys = listActions({ context: 'develop' }).filter((action) => action.id.startsWith('develop.brush'));
  }));
  const brushKey = (id) => formatShortcut(brushKeys.find((action) => action.id === id)?.shortcut);
  const brushBar = $derived(brushSpecs({
    size: { tooltipKey: 'manualEdit.masks.brushSizeHint',
      tooltipParams: { larger: brushKey('develop.brushLarger'), smaller: brushKey('develop.brushSmaller') } },
    feather: { tooltipKey: 'manualEdit.masks.brushFeatherHint',
      tooltipParams: { softer: brushKey('develop.brushSofter'), harder: brushKey('develop.brushHarder') } },
  }));
  const canUndoStroke = $derived((maskUiState.brushUndoDepth[maskId(active)] ?? 0) > 0);

  const smoothnessSpec = $derived({
    labelKey: 'manualEdit.masks.smoothness', min: 0, max: 100, step: 1, defaultValue: 50,
    value: data.smoothness ?? 50, commit: (value) => maskActions()?.update(maskId(active), 'smoothness', value),
  });

  function setDepthBand(near, far) {
    maskActions()?.replace(updateMaskList(masks, maskId(active), (current) => ({ ...current, near: near / 100, far: far / 100 })));
  }

  // Drag by the grip or any empty spot; double click sends it home. Offsets
  // clamp to the pane in whole pixels (so a clamped offset compares equal and
  // settles), keeping the left grip reachable.
  let drag = null;
  let bar = $state(null);
  function clamped(offset) {
    const pane = bar?.parentElement?.getBoundingClientRect();
    const box = bar?.getBoundingClientRect();
    if (!pane || !box) return offset;
    const current = maskUiState.toolbarOffset;
    const left = box.left - current.x;
    const top = box.top - current.y;
    return {
      x: Math.round(Math.max(pane.left - left, Math.min(offset.x, pane.right - box.width - left))),
      y: Math.round(Math.max(pane.top - top, Math.min(offset.y, pane.bottom - box.height - top))),
    };
  }
  // The observer calls back outside any effect, so refitting the offset does
  // not run this effect again; it also fires once on observe, for a stale
  // offset from a larger window.
  $effect(() => {
    if (!bar) return;
    const observer = new ResizeObserver(() => {
      const current = maskUiState.toolbarOffset;
      const next = clamped(current);
      if (next.x !== current.x || next.y !== current.y) setToolbarOffset(next);
    });
    observer.observe(bar.parentElement);
    observer.observe(bar);
    return () => observer.disconnect();
  });
  const handle = (event) => !event.target.closest('button:not(.grip), input, .density, .strip');
  function startDrag(event) {
    if (event.button !== 0 || !handle(event)) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture?.(event.pointerId);
    drag = { x: event.clientX - maskUiState.toolbarOffset.x, y: event.clientY - maskUiState.toolbarOffset.y };
  }
  function moveDrag(event) {
    if (!drag) return;
    event.preventDefault();
    setToolbarOffset(clamped({ x: event.clientX - drag.x, y: event.clientY - drag.y }));
  }
  function endDrag() {
    drag = null;
  }
</script>

{#if shown}
  <div
    bind:this={bar}
    class="mask-toolbar"
    style="translate: {maskUiState.toolbarOffset.x}px {maskUiState.toolbarOffset.y}px"
    role="toolbar"
    tabindex="-1"
    aria-label={t('manualEdit.masks.toolbar.label')}
    onpointerdown={startDrag} onpointermove={moveDrag} onpointerup={endDrag} onpointercancel={endDrag}
  >
    {#if strip === 'people'}
      <div class="strip">{#key maskId(active)}<FacePartControls mask={active} compact />{/key}</div>
    {:else if strip === 'regions'}
      <div class="strip"><LandscapeRegions mask={active} onreplace={(next) => maskActions()?.replace(next)} /></div>
    {:else if strip === 'luminance'}
      <div class="strip range-strip">
        {#key maskId(active)}<MaskRangeControls mask={active} compact view={overlayOn} />{/key}
      </div>
    {:else if strip === 'depth'}
      <div class="strip range-strip">
        <DepthFocusBand compact labelKey="manualEdit.masks.types.DepthRange" lower={(data.near ?? 0) * 100} upper={(data.far ?? 0.5) * 100}
          feather={data.feather ?? 0.05} onchange={setDepthBand} />
      </div>
    {:else if strip === 'brush'}
      <div class="strip brush">
        {#each brushBar as spec (spec.labelKey)}
          <div class="density"><Slider {spec} variant="develop" scrub /></div>
        {/each}
        <span class="sep"></span>
        <!-- Paint or erase, one of the two: Ctrl or Alt held while painting swaps them. -->
        <div class="segmented" role="radiogroup" aria-label={t('manualEdit.masks.types.Brush')}>
          <button type="button" class="tool" class:on={!maskUiState.brushErase} role="radio" aria-checked={!maskUiState.brushErase}
            title={t('manualEdit.masks.brushPaint')} aria-label={t('manualEdit.masks.brushPaint')} onclick={() => setBrushErase(false)}>
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M11.5 2.5 13.5 4.5 7 11l-2.5.5L5 9Z M3 13.5c1-.2 1.5-.8 1.5-2" /></svg>
          </button>
          <button type="button" class="tool" class:on={maskUiState.brushErase} role="radio" aria-checked={maskUiState.brushErase}
            title={t('manualEdit.masks.brushErase')} aria-label={t('manualEdit.masks.brushErase')} onclick={() => setBrushErase(true)}>
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M9.5 3 13 6.5 7.5 12H4.5L3 10.5Z M6.5 6l3.5 3.5 M7.5 12H13" /></svg>
          </button>
        </div>
        <span class="sep"></span>
        <button type="button" class="tool" class:on={!!data.auto_mask} aria-pressed={!!data.auto_mask}
          title={t('manualEdit.masks.autoMask')} aria-label={t('manualEdit.masks.autoMask')}
          onclick={() => maskActions()?.update(maskId(active), 'auto_mask', !data.auto_mask)}>
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 2.5v6a4 4 0 0 0 8 0v-6M4 5.5h2.5M9.5 5.5H12" /></svg>
        </button>
        <button type="button" class="tool" disabled={!canUndoStroke}
          aria-label={t('manualEdit.masks.undoStroke')} onclick={requestBrushUndo}>
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5.5 6.5H10a3 3 0 0 1 0 6H7.5M5.5 6.5 8 4M5.5 6.5 8 9" /></svg>
        </button>
        {#if maskUiState.brushUploadError}
          <span class="strip-error" role="status">{t('manualEdit.masks.brushUploadUnavailable')}</span>
        {/if}
      </div>
    {/if}
    <div class="bar">
      <button type="button" class="grip" aria-label={t('manualEdit.masks.toolbar.move')}
        ondblclick={() => setToolbarOffset({ x: 0, y: 0 })}>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5 3h.01M11 3h.01M5 8h.01M11 8h.01M5 13h.01M11 13h.01" /></svg>
      </button>
      {#if canOverlay}
        <!-- The eye wears the overlay's colour; resting on it opens the colours. -->
        <div class="overlay-tools" role="group" aria-label={t('manualEdit.masks.toolbar.overlayColor')}>
          <button type="button" class="tool tint-{overlayOn ? maskUiState.overlayColor : 'none'}" class:on={overlayOn} aria-pressed={overlayOn}
            aria-label={t(overlayOn ? 'manualEdit.masks.hideOverlay' : 'manualEdit.masks.showOverlay')}
            onclick={() => setMaskOverlay(!maskUiState.overlay)}>
            <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M2 9s3-4 7-4 7 4 7 4-3 4-7 4-7-4-7-4Z" /><circle cx="9" cy="9" r="2" /></svg>
          </button>
          <span class="swatches">
            {#each OVERLAY_COLORS as color (color)}
              <button type="button" class="tool swatch" class:on={maskUiState.overlayColor === color}
                aria-pressed={maskUiState.overlayColor === color} aria-label={t(`manualEdit.masks.toolbar.colors.${color}`)} onclick={() => setOverlayColor(color)}>
                <span class="dot tint-{color}"></span>
              </button>
            {/each}
          </span>
        </div>
      {/if}
      <span class="sep"></span>
      {#each MASK_COMBINATION_MODES as mode (mode)}
        <button type="button" class="tool mode" class:on={picking && maskUiState.clickMode === mode}
          aria-haspopup="menu" aria-label={t(`manualEdit.masks.combineWith.${mode}`)}
          title={t(`manualEdit.masks.combineWith.${mode}`)} onclick={(event) => openJoin(event, mode)}>
          <svg viewBox="0 0 16 16" aria-hidden="true">
            {#if mode === 'Intersect'}
              <circle cx="6" cy="8" r="4" /><circle cx="10" cy="8" r="4" /><path class="filled" d="M8 4.54A4 4 0 0 1 8 11.46A4 4 0 0 1 8 4.54Z" />
            {:else}
              <path d={mode === 'Subtract' ? 'M3 8h10' : 'M8 3v10M3 8h10'} />
            {/if}
          </svg>
        </button>
      {/each}
      <!-- The area click redraws a subject's own area; any other mask joins one from the + menu. -->
      {#if type === 'Subject'}
      <button type="button" class="tool" class:on={picking && !maskUiState.clickMode} aria-pressed={picking && !maskUiState.clickMode}
        title={t('manualEdit.masks.clickSelect.pick')} aria-label={t('manualEdit.masks.clickSelect.pick')} onclick={clickArea}>
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2 5.5V2h3.5M10.5 2H14v3.5M14 10.5V14h-3.5M5.5 14H2v-3.5" /><circle class="filled" cx="8" cy="8" r="1.1" /></svg>
      </button>
      {/if}
      {#if 'density' in data}
        <span class="sep"></span>
        <div class="density">{#key maskId(active)}<Slider spec={maskDensity} variant="develop" scrub />{/key}</div>
      {/if}
      {#if maskFeather}
        <span class="sep"></span>
        <div class="density">{#key maskId(active)}<Slider spec={maskFeather} variant="develop" scrub />{/key}</div>
      {/if}
      {#if type === 'Range'}
        <span class="sep"></span>
        <div class="density">{#key maskId(active)}<Slider spec={smoothnessSpec} variant="develop" scrub />{/key}</div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .mask-toolbar {
    position: absolute;
    /* Centred by its margins: `left: 50%` would cap its width at half the pane. */
    right: 0;
    bottom: var(--space-md);
    left: 0;
    z-index: 3;
    display: grid;
    gap: var(--space-2xs);
    justify-items: center;
    width: max-content;
    max-width: calc(100% - var(--space-xl) * 2);
    margin-inline: auto;
    pointer-events: none;
  }
  .strip, .bar {
    pointer-events: auto;
    background: color-mix(in srgb, var(--bg-elevated) 92%, transparent);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
  }
  .strip {
    max-width: 100%;
    min-width: 0;
    box-sizing: border-box;
    padding: var(--space-xs) var(--space-sm);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    border-radius: var(--radius-pill);
    cursor: grab;
    touch-action: none;
  }
  .bar:active { cursor: grabbing; }
  .grip, .tool {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2xs);
    min-width: var(--space-xl);
    height: var(--space-xl);
    padding: 0 var(--space-2xs);
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: var(--radius-pill);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
    cursor: pointer;
  }
  .grip { cursor: inherit; min-width: var(--space-lg); padding: 0; }
  .tool:hover, .tool:focus-visible { color: var(--text-bright); background: var(--bg-subtle); outline: none; }
  .tool.on { color: var(--primary); background: var(--primary-bg); }
  .tool svg, .grip svg { width: var(--space-md); height: var(--space-md); fill: none; stroke: currentColor; stroke-width: 1.5; stroke-linecap: round; stroke-linejoin: round; }
  .grip svg { stroke-width: 2.4; }
  .tool .filled { fill: currentColor; stroke: none; }
  .overlay-tools { display: inline-flex; align-items: center; }
  /* Opens after half a second of rest on the eye, at once from the keyboard;
     closes as soon as the pointer leaves. */
  .swatches {
    display: inline-flex;
    max-width: 0;
    overflow: hidden;
    opacity: 0;
    transition: max-width var(--dur-base) var(--ease-out), opacity var(--dur-fast) var(--ease-out);
  }
  .overlay-tools:hover .swatches { max-width: calc(var(--space-lg) * 4); opacity: 1; transition-delay: 500ms; }
  .overlay-tools:focus-within .swatches { max-width: calc(var(--space-lg) * 4); opacity: 1; }
  .swatch { min-width: var(--space-lg); }
  .tint-primary { color: var(--primary); }
  .tint-success { color: var(--success); }
  .tint-text-bright { color: var(--text-bright); }
  .dot { width: var(--space-sm); height: var(--space-sm); border-radius: 50%; background: color-mix(in srgb, currentColor 45%, transparent); box-shadow: inset 0 0 0 2px currentColor; }
  .sep { width: 1px; height: var(--space-md); margin: 0 var(--space-3xs); background: var(--border-light); }
  /* A value dragged sideways from its label or its number (Shift for fine
     steps): the slider's own number without its track, as tall as the tools
     so the whole control is the handle. Fixed tabular width: the number does
     not move while it changes. */
  .strip.range-strip { display: flex; align-items: center; gap: var(--space-xs); padding: var(--space-3xs) var(--space-xs); border-radius: var(--radius-pill); }
  .strip.brush { display: flex; align-items: center; gap: var(--space-3xs); padding: var(--space-3xs); border-radius: var(--radius-pill); }
  .tool:disabled { cursor: default; opacity: 0.4; }
  .segmented { display: inline-flex; gap: var(--space-3xs); }
  .strip-error { padding: 0 var(--space-xs); color: var(--error); font: var(--fs-2xs) / 1.3 var(--mono); }
  .density { display: flex; align-items: stretch; height: var(--space-xl); border-radius: var(--radius-pill); }
  .density:hover { background: var(--bg-subtle); }
  .density :global(.me-slider) { grid-template-columns: auto 5ch; column-gap: var(--space-2xs); padding: 0 var(--space-xs); }
  .density :global(.me-slider-label), .density :global(.me-slider-value) { align-self: stretch; }
  .density :global(.me-slider-track), .density :global(.me-slider-range) { display: none; }
  .density :global(.me-slider-value) { text-align: left; }
  .density :global(.me-slider-label-text) { font: 600 var(--fs-2xs) / 1 var(--mono); text-transform: uppercase; letter-spacing: var(--track-snug); color: var(--text-muted); }
</style>
