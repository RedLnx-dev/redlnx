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
  // Background regions, one layer each: the first chosen is this mask, others
  // are layers above; a region with a layer selects it. An imported mask
  // adding regions keeps its ticks; a Background component picks one.
  import { manualEdit, selectReadable } from '../lib/store-bridge.js';
  import {
    backgroundWithoutSky, createMask, defaultMaskAdjustments, isBackgroundWithoutSky, isGeneratedName, isLandscapeMask, LANDSCAPE_REGIONS,
    landscapeRegion as region, maskData, maskId, maskType,
  } from '../lib/masks.js';
  import { findMask, replaceMask, rootOf } from '../lib/mask-tree.js';
  import { selectMask, wheelScrollX } from '../lib/mask-ui-state.svelte.js';
  import MaskTypeIcon from '../atoms/MaskTypeIcon.svelte';
  import { onDestroy } from 'svelte';
  import { setHoverPreview } from '../lib/mask-ui-state.svelte.js';
  import { getMaskPreview } from '../../features/manual-edit/api.js';
  import { maskPreviewOf } from '../MaskOverlay.svelte';
  import { t } from '../lib/i18n.js';

  let { mask, onreplace } = $props();

  const masksSlice = selectReadable((state) => state?.adjustments?.masks);
  const id = $derived(maskId(mask));
  const root = $derived(rootOf($masksSlice ?? [], id) ?? mask);
  // The landscape mask the ticks edit: the top-level one, or none.
  const group = $derived(isLandscapeMask(root) ? root : null);
  const leaves = $derived(group ? (maskType(group) === 'Combined' ? maskData(group).components : [group]) : [mask]);
  const ticked = $derived(new Set(leaves.map(region).filter(Boolean)));
  const combined = $derived(!!group && maskType(group) === 'Combined' && maskData(group).mode === 'Add');
  const regionOf = (layer) => (maskType(layer) === 'Background' || isBackgroundWithoutSky(layer) ? 'Background' : region(layer));
  const layerFor = (name) => ($masksSlice ?? []).find((layer) =>
    (maskType(layer) !== 'Combined' || isBackgroundWithoutSky(layer)) && regionOf(layer) === name);
  const regionOn = (name) => (combined ? (name === 'Background' ? ticked.size === 0 : ticked.has(name)) : !!layerFor(name));
  // The regions under their two families, always open:
  // folding them would move the strip under the pointer.
  const REGION_GROUPS = [
    { key: 'natural', regions: ['Mountains', 'Water', 'Vegetation', 'NaturalGround'] },
    { key: 'artificial', regions: ['ArtificialGround', 'Architecture'] },
  ];

  /// The top-level mask with `regions` as its components, keeping its id,
  /// name, switch and adjustments: one region is a mask of its own, none the
  /// whole background.
  function landscapeMask(regions) {
    const top = maskData(group);
    const existing = new Map(leaves.map((leaf) => [region(leaf), leaf]));
    const component = (name) => existing.get(name) ?? createMask(name);
    // A mask of its own: the correction's sliders, the leaf's own edge.
    const alone = (leaf, type) => ({ [type]: {
      ...maskData(leaf), id: top.id, name: top.name, enabled: top.enabled,
      adjustments: { ...top.adjustments, selection_refinement: maskData(leaf).adjustments.selection_refinement },
    } });
    if (regions.length === 0) {
      return alone(leaves.find((leaf) => maskType(leaf) === 'Background') ?? createMask('Background'), 'Background');
    }
    if (regions.length === 1) return alone(component(regions[0]), 'Sky');
    return { Combined: {
      id: top.id,
      name: top.name,
      enabled: top.enabled,
      adjustments: top.adjustments,
      mode: 'Add',
      components: regions.map((name) => {
        const leaf = component(name);
        const data = maskData(leaf);
        // A component shares no id with the mask that holds it.
        const own = data.id === top.id ? crypto.randomUUID() : data.id;
        return { Sky: { ...data, id: own, enabled: true, adjustments: { ...defaultMaskAdjustments(), selection_refinement: data.adjustments.selection_refinement } } };
      }),
    } };
  }

  /// `name` null: every region off, the whole background again.
  function toggle(name, on) {
    const regions = name ? LANDSCAPE_REGIONS.filter((candidate) => (candidate === name ? on : ticked.has(candidate))) : [];
    const next = landscapeMask(regions);
    const current = manualEdit.getState()?.adjustments?.masks ?? [];
    const nextMasks = replaceMask(current, maskId(group), next);
    onreplace?.(nextMasks);
    if (!findMask(nextMasks, id)) selectMask(maskId(next));
  }

  // Hover tint per region, read from the single landscape pass once per
  // region, photo and geometry; requests are cached, so a sweep asks once.
  const previews = new Map();
  let hovering = '';
  async function hoverOn(name) {
    hovering = name;
    const state = manualEdit.getState();
    const key = JSON.stringify([state?.photoPath, state?.adjustments?.transform ?? null, state?.adjustments?.lens_corrections ?? null, name]);
    let request = previews.get(key);
    if (!request) {
      request = getMaskPreview('', name, 100, false, true, state?.adjustments?.transform).then(maskPreviewOf).catch(() => null);
      previews.set(key, request);
    }
    const preview = await request;
    if (!preview?.weights) {
      if (previews.get(key) === request) previews.delete(key);
      return;
    }
    if (hovering === name) setHoverPreview(preview);
  }
  function hoverOff() {
    hovering = '';
    setHoverPreview(null);
  }
  onDestroy(hoverOff);

  function pick(name) {
    if (combined) {
      if (name === 'Background') toggle(null, false);
      else toggle(name, !ticked.has(name));
      return;
    }
    const layer = layerFor(name);
    if (layer) {
      selectMask(maskId(layer));
      return;
    }
    const masks = manualEdit.getState()?.adjustments?.masks ?? [];
    const label = t(`manualEdit.masks.types.${name}`);
    const fresh = maskData(createMask(name));
    const data = maskData(group);
    if (name === 'Background') {
      const at = masks.indexOf(group);
      onreplace?.([...masks.slice(0, at), backgroundWithoutSky({ id: fresh.id, name: label }), ...masks.slice(at)]);
      selectMask(fresh.id);
      return;
    }
    const type = 'Sky';
    if (regionOf(group) === 'Background') {
      onreplace?.(replaceMask(masks, data.id, { [type]: {
        ...fresh, id: data.id, name: isGeneratedName(data.name) ? label : data.name, enabled: data.enabled, adjustments: data.adjustments,
      } }));
      return;
    }
    const at = masks.indexOf(group);
    onreplace?.([...masks.slice(0, at), { [type]: { ...fresh, name: label } }, ...masks.slice(at)]);
    selectMask(fresh.id);
  }

  /// A Background component of a mixed mask: what it selects, in place.
  function choose(name) {
    const data = maskData(mask);
    const fresh = maskData(createMask(name));
    const type = name === 'Background' ? 'Background' : 'Sky';
    const current = manualEdit.getState()?.adjustments?.masks ?? [];
    onreplace?.(replaceMask(current, id, { [type]: { ...fresh, id: data.id, enabled: data.enabled, adjustments: data.adjustments } }));
  }
</script>

{#if group}
  <div class="regions" use:wheelScrollX role="group" aria-label={t('manualEdit.masks.regions')}>
    <button type="button" role="checkbox" class="chip" class:on={regionOn('Background')} aria-checked={regionOn('Background')}
      onclick={() => pick('Background')}><MaskTypeIcon type="Background" /><span class="label keep">{t('manualEdit.masks.wholeBackground')}</span></button>
    <span class="sep" aria-hidden="true"></span>
    {#each REGION_GROUPS as entry, index (entry.key)}
      {#if index}<span class="sep" aria-hidden="true"></span>{/if}
      <span class="family">
        <svg class="family-icon" viewBox="0 0 16 16" aria-hidden="true">
          {#if entry.key === 'natural'}
            <path d="M3 13c0-5.5 4-9.5 10-10-.5 6-4.5 10-10 10ZM3 13l5.5-5.5" />
          {:else}
            <path d="M3 13.5V5l4-2.5v11M7 13.5V7h6v6.5M2 13.5h12M9.5 9.5h1M9.5 11.5h1" />
          {/if}
        </svg>
        {t(`manualEdit.masks.regionGroups.${entry.key}`)}
      </span>
      <span class="members" role="group" aria-label={t(`manualEdit.masks.regionGroups.${entry.key}`)}>
        {#each entry.regions as name (name)}
          <button type="button" role="checkbox" class="chip" class:on={regionOn(name)} aria-checked={regionOn(name)}
            onclick={() => pick(name)} onpointerenter={() => hoverOn(name)} onpointerleave={hoverOff}
            ><MaskTypeIcon type={name} /><span class="label">{t(`manualEdit.masks.types.${name}`)}</span></button>
        {/each}
      </span>
    {/each}
  </div>
{:else}
  <div class="regions" use:wheelScrollX role="radiogroup" aria-label={t('manualEdit.masks.regions')}>
    {#each ['Background', ...LANDSCAPE_REGIONS] as name (name)}
      {@const on = (region(mask) ?? 'Background') === name}
      <button type="button" role="radio" class="chip" class:on aria-checked={on} onclick={() => choose(name)}>
        <MaskTypeIcon type={name} />{t(`manualEdit.masks.types.${name}`)}
      </button>
    {/each}
  </div>
{/if}

<style>
  .regions { display: flex; gap: var(--space-3xs); min-width: 0; overflow-x: auto; scrollbar-width: none; }
  .chip {
    display: inline-flex;
    flex: none;
    align-items: center;
    white-space: nowrap;
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: var(--radius);
    font: var(--fs-3xs) / 1.3 var(--mono);
    text-transform: uppercase;
    cursor: pointer;
  }
  .chip:hover, .chip:focus-visible { color: var(--text-bright); background: var(--bg-subtle); outline: none; }
  .members { display: flex; flex: none; gap: var(--space-3xs); }
  .family { display: inline-flex; flex: none; align-items: center; gap: var(--space-3xs); color: var(--text-muted); font: var(--fs-3xs) / 1.3 var(--mono); text-transform: uppercase; }
  .sep { flex: none; align-self: stretch; width: 1px; margin: var(--space-3xs); background: var(--border-light); }
  /* The icon alone until the pointer or the focus is on the chip, or the
     chip is on: then its name opens beside it. */
  .label {
    max-width: 0;
    margin-left: 0;
    overflow: hidden;
    opacity: 0;
    white-space: nowrap;
    transition: max-width var(--dur-base) var(--ease-out), margin-left var(--dur-base) var(--ease-out), opacity var(--dur-fast) var(--ease-out);
  }
  .chip:hover .label, .chip:focus-visible .label, .chip.on .label, .label.keep {
    max-width: 20ch;
    margin-left: var(--space-3xs);
    opacity: 1;
  }
  .family-icon { flex: none; width: var(--space-sm); height: var(--space-sm); fill: none; stroke: currentColor; stroke-width: 1.4; stroke-linecap: round; stroke-linejoin: round; }
  .chip :global(.mask-type-icon) { width: var(--space-sm); height: var(--space-sm); }
  .chip.on { color: var(--primary); background: var(--primary-bg); }
  .chip.on:disabled { cursor: default; }
</style>
