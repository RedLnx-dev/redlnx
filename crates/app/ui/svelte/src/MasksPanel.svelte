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
  import MaskEditor from './MaskEditor.svelte';
  import MaskAddMenu from './molecules/MaskAddMenu.svelte';
  import MaskStack from './molecules/MaskStack.svelte';
  import MaskCreateChoices from './molecules/MaskCreateChoices.svelte';
  import { manualEdit, selectReadable } from './lib/store-bridge.js';
  import {
    backgroundWithoutSky,
    createMask,
    maskData,
    maskId,
    maskType,
    nextMaskName,
    OVERLAY_MASK_TYPES,
    SELECTION_MAP_TYPES,
    SEMANTIC_MASK_TYPES,
    semanticPreviewArgs,
  } from './lib/masks.js';
  import {
    combineMask, deleteMask, findMask, flattenMasks, insertAfter, moveMask, rootOf, updateMaskPath, withFreshIds,
  } from './lib/mask-tree.js';
  import {
    beginGeometryCreation,
    finishGeometryCreation,
    maskOverlayAltHold,
    maskUiState,
    registerMaskActions,
    selectMask,
    setClickSelect,
    setMaskWork,
    setSemanticPreview,
    toggleMaskOverlay,
  } from './lib/mask-ui-state.svelte.js';
  import { invertPath } from './lib/mask-context-menu.js';
  import { follower } from './lib/follower.js';
  import { pickRangeAt } from './lib/mask-at-point.js';
  import { copyMaskSelections, getMaskPreview, pickDepth, prepareDepthMap } from '../../features/manual-edit/api.js';
  import { showToast } from '../../shared/toast.js';
  import { maskPreviewOf } from './MaskOverlay.svelte';
  import { t } from './lib/i18n.js';

  // Slices, not the whole store: a slider elsewhere in Develop notifies the
  // store on every sample, and none of it is this panel's business.
  const hasEdit = selectReadable((state) => !!state?.adjustments);
  const masksSlice = selectReadable((state) => state?.adjustments?.masks);
  const photoSlice = selectReadable((state) => state?.photoPath);
  const transformSlice = selectReadable((state) => state?.adjustments?.transform);
  const lensSlice = selectReadable((state) => state?.adjustments?.lens_corrections);

  const masks = $derived($masksSlice ?? []);
  // Retouch's skin fixes are masks the Retouch panel owns: not listed here.
  const layers = $derived(masks.filter((mask) => !maskData(mask).adjustments?.retouch));
  const rows = $derived(flattenMasks(layers));
  const activeMask = $derived(
    findMask(layers, maskUiState.activeId) ?? layers[0] ?? null,
  );
  const activeRow = $derived(rows.find((row) => row.id === maskId(activeMask)));
  const isComponent = $derived(activeRow?.parentId != null);
  let stackView = $state(null);
  let statuses = $state({});
  let previewError = $state(false);
  let producerFailure = $state('');
  let unavailableReason = $state('');
  let depthNotice = $state('');
  // How deep the band starts around a depth picked on the photo.
  const DEPTH_BAND = 0.2;
  const activeType = $derived(maskType(activeMask));
  const activeStatus = $derived(activeMask ? statuses[maskId(activeMask)] : '');
  const overlayShown = $derived(maskUiState.overlay || maskUiState.overlayHold);
  const overlayNotice = $derived(
    !overlayShown || !SEMANTIC_MASK_TYPES.has(activeType) || SELECTION_MAP_TYPES.has(activeType)
      ? ''
      : activeStatus === 'in-flight'
        ? t('manualEdit.masks.overlayWaiting')
        : activeStatus === 'not-started' || (activeStatus === 'ready' && !maskUiState.semanticPreview)
          ? t('manualEdit.masks.overlayEmpty')
          : '',
  );

  // The active mask's selection being drawn is the photo's wait.
  $effect(() => {
    setMaskWork('selection', activeStatus === 'in-flight');
    return () => setMaskWork('selection', false);
  });

  $effect(() => {
    const nextId = activeMask ? maskId(activeMask) : '';
    if (nextId !== maskUiState.activeId) selectMask(nextId);
  });

  $effect(() => {
    const onKey = (event) => {
      const target = event.target;
      if (
        event.altKey ||
        event.ctrlKey ||
        event.metaKey ||
        target?.matches?.('input, textarea, select, [contenteditable="true"]') ||
        target?.closest?.('[role="menu"]') ||
        !activeMask
      ) return;
      const key = event.key.toLowerCase();
      const data = maskData(activeMask);
      if (key === 'o' && OVERLAY_MASK_TYPES.has(activeType)) {
        event.preventDefault();
        toggleMaskOverlay();
      } else if (key === 'delete' || key === 'backspace') {
        event.preventDefault();
        remove(maskId(activeMask));
      } else if (key === 'x' && invertPath(activeMask)) {
        event.preventDefault();
        const path = invertPath(activeMask);
        update(maskId(activeMask), path, !path.split('.').reduce((value, part) => value?.[part], data));
      }
    };
    document.addEventListener('keydown', onKey);
    return () => document.removeEventListener('keydown', onKey);
  });

  // Semantic selections as strings, so unrelated notifies and Density drags do
  // not re-run the polling effects.
  const semanticMasks = $derived(rows.map((row) => row.mask).filter((mask) => SEMANTIC_MASK_TYPES.has(maskType(mask))));
  // Producers skip a mask that is off or in an off group: it stays
  // `not-started`, polled but not awaited until switched on.
  const offIds = (list, off = false) => list.flatMap((mask) => {
    const data = maskData(mask);
    const own = off || data.enabled === false;
    return [...(own ? [data.id] : []), ...(maskType(mask) === 'Combined' ? offIds(data.components, own) : [])];
  });
  const semanticKey = $derived.by(() => {
    const off = new Set(offIds(layers));
    return JSON.stringify(semanticMasks.map((mask) => {
      const args = semanticPreviewArgs(mask);
      return { maskId: args.maskId, maskKind: args.maskKind, off: off.has(args.maskId) };
    }));
  });
  // Exact selections follow the lens geometry: a correction change can make
  // one unavailable or bring it back.
  const lensKey = $derived(JSON.stringify($lensSlice ?? null));

  // Producer states, polled while one is still being drawn; no weights.
  $effect(() => {
    const photoPath = $photoSlice;
    const wanted = JSON.parse(semanticKey);
    lensKey;
    if (!photoPath || !wanted.length) {
      statuses = {};
      previewError = false;
      producerFailure = '';
      unavailableReason = '';
      return;
    }
    let cancelled = false;
    let timer = null;
    // Two minutes of asking at most: a producer that never answers does not
    // keep the panel polling; any change to the selections asks again.
    let polls = 160;
    const refresh = async () => {
      const transform = manualEdit.getState()?.adjustments?.transform;
      const results = await Promise.allSettled(
        wanted.map((args) => getMaskPreview(args.maskId, args.maskKind, 100, false, false, transform)),
      );
      if (cancelled) return;
      const nextStatuses = {};
      let failed = false;
      let failureReason = '';
      let selectionReason = '';
      const activeId = maskUiState.activeId;
      results.forEach((result, index) => {
        const id = wanted[index].maskId;
        if (result.status !== 'fulfilled') {
          nextStatuses[id] = 'unavailable';
          failed = true;
          return;
        }
        nextStatuses[id] = result.value.status;
        if (result.value.status === 'failed' && (id === activeId || !failureReason)) {
          failureReason = result.value.reason || '';
        }
        if (result.value.status === 'unavailable' && (id === activeId || !selectionReason)) {
          selectionReason = result.value.reason || t('manualEdit.masks.status.unavailable');
        }
      });
      if (JSON.stringify(nextStatuses) !== JSON.stringify(statuses)) statuses = nextStatuses;
      previewError = failed;
      producerFailure = failureReason;
      unavailableReason = selectionReason;
      const settled = !failed && wanted.every((args) => args.off || ['ready', 'failed', 'unavailable'].includes(nextStatuses[args.maskId]));
      if (!settled && --polls > 0) timer = setTimeout(refresh, 750);
    };
    void refresh();
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  });

  // Active selection weights, once per selection, frame and readiness; one in
  // flight, newest key next. A result differing only in density or invert
  // still lands, one preview behind a Density drag.
  const weightsKey = $derived.by(() => {
    if (!overlayShown || !activeMask || !SEMANTIC_MASK_TYPES.has(activeType) || SELECTION_MAP_TYPES.has(activeType)) return '';
    if (statuses[maskId(activeMask)] !== 'ready') return '';
    return JSON.stringify([$photoSlice, semanticPreviewArgs(activeMask), $transformSlice ?? null, lensKey]);
  });
  let weightsTarget = '';
  const wantWeights = follower(
    ({ args, transform }) => getMaskPreview(args.maskId, args.maskKind, args.density, args.invert, true, transform)
      .then(maskPreviewOf),
    (preview, job, latest) => {
      if (latest || job.input.target === weightsTarget) setSemanticPreview(preview?.weights ? preview : null);
    },
  );
  $effect(() => {
    const key = weightsKey;
    if (!key) {
      setSemanticPreview(null);
      return;
    }
    const [photo, args, transform, lens] = JSON.parse(key);
    weightsTarget = JSON.stringify([photo, args.maskId, args.maskKind, transform, lens]);
    wantWeights(key, { args, transform, target: weightsTarget });
    return () => {
      weightsTarget = '';
      wantWeights('');
    };
  });

  function commit(next) {
    manualEdit.setAdjustmentField('masks', next);
  }

  /// A new mask, or with `mode` a component joined to the mask holding
  /// `targetId`: the group is the correction the XMP stores, so a component
  /// always joins at its top level.
  // `at`, a point of the photo, seeds what a point can: a radial's or a
  // gradient's centre, a range's colour or luminance, a depth band around the
  // depth there.
  async function add(type, mode = null, targetId = maskId(activeMask), at = null) {
    setClickSelect(false);
    const mask = createMask(type);
    if (type === 'Radial' && at) {
      mask.Radial.center_x = at.x;
      mask.Radial.center_y = at.y;
    }
    if (type === 'Linear' && at) {
      const linear = mask.Linear;
      const [dx, dy] = [at.x - (linear.start_x + linear.end_x) / 2, at.y - (linear.start_y + linear.end_y) / 2];
      Object.assign(linear, { start_x: linear.start_x + dx, end_x: linear.end_x + dx, start_y: linear.start_y + dy, end_y: linear.end_y + dy });
    }
    if (type === 'DepthRange') {
      const photoPath = $photoSlice;
      depthNotice = '';
      setMaskWork('depth', true);
      try {
        const prepared = await prepareDepthMap();
        if (photoPath !== manualEdit.getState()?.photoPath || prepared.photoPath !== photoPath) return;
        mask.DepthRange.depth_ref = prepared.depthRef;
        if (at) {
          const depth = await pickDepth(at.x, at.y, prepared.depthRef, manualEdit.getState());
          if (photoPath !== manualEdit.getState()?.photoPath) return;
          mask.DepthRange.near = Math.max(0, depth - DEPTH_BAND / 2);
          mask.DepthRange.far = Math.min(1, depth + DEPTH_BAND / 2);
        }
        depthNotice = prepared.provider === 'CPU' ? t('manualEdit.masks.depthCpu') : '';
      } catch (error) {
        if (photoPath === manualEdit.getState()?.photoPath) depthNotice = String(error);
        return;
      } finally {
        setMaskWork('depth', false);
      }
    }
    const current = manualEdit.getState()?.adjustments?.masks ?? [];
    const id = maskId(mask);
    if (mode) {
      const root = rootOf(current, targetId);
      if (!root) return;
      commit(combineMask(current, maskId(root), mode, mask, crypto.randomUUID()));
    } else if (type === 'Background') {
      commit([backgroundWithoutSky({ id, name: nextMaskName(current), adjustments: maskData(mask).adjustments }), ...current]);
    } else {
      commit([{ [maskType(mask)]: { ...maskData(mask), name: nextMaskName(current) } }, ...current]);
    }
    selectMask(id, !mode);
    if (!at && (type === 'Radial' || type === 'Linear')) beginGeometryCreation(id);
    else finishGeometryCreation();
    if (at && (type === 'ColorRange' || type === 'LuminanceRange')) {
      pickRangeAt(at, id).catch((error) => showToast(String(error), 'error'));
    }
  }

  function update(id, path, value) {
    commit(updateMaskPath(masks, id, path, value));
  }

  function remove(id) {
    const index = rows.findIndex((row) => row.id === id);
    const selectedId = maskUiState.activeId;
    const siblings = rows.filter((row) => row.ownerId === rows[index]?.ownerId && row.id !== id);
    const next = deleteMask(masks, id);
    commit(next);
    if (!findMask(next, maskUiState.geometryCreateId)) finishGeometryCreation();
    if (!findMask(next, selectedId)) {
      const nextRows = flattenMasks(next);
      const survivor = siblings.find((row) => findMask(next, row.id));
      selectMask(survivor?.id ?? nextRows[Math.min(index, nextRows.length - 1)]?.id ?? '');
    }
    void stackView?.focusSelection();
  }

  /// The mask (or component) again, right after itself, with fresh ids; a
  /// selection drawn from its own raster keeps drawing the same pixels.
  async function duplicate(id) {
    const source = findMask(masks, id);
    if (!source) return;
    const pairs = [];
    const copy = withFreshIds(source, (old) => {
      const fresh = /^ed17ed/i.test(old ?? '') ? `ed17ed${crypto.randomUUID().slice(6)}` : crypto.randomUUID();
      pairs.push([old, fresh]);
      return fresh;
    });
    const photoPath = $photoSlice;
    try {
      await copyMaskSelections(photoPath, pairs);
    } catch (error) {
      producerFailure = String(error?.message ?? error);
      return;
    }
    if (photoPath !== manualEdit.getState()?.photoPath) return;
    const current = manualEdit.getState()?.adjustments?.masks ?? [];
    if (!findMask(current, id)) return;
    const top = current.some((mask) => maskId(mask) === id);
    const named = top
      ? { [maskType(copy)]: { ...maskData(copy), name: t('manualEdit.masks.copyName', { name: maskData(source).name || nextMaskName(current) }) } }
      : copy;
    commit(insertAfter(current, id, named));
    selectMask(maskId(named));
  }

  function activate(id) {
    if (maskUiState.geometryCreateId && maskUiState.geometryCreateId !== id) {
      finishGeometryCreation();
    }
    selectMask(id);
  }

  $effect(() => registerMaskActions({ add, update, replace: commit }));
</script>

<div class="masks-panel" use:maskOverlayAltHold>
  {#if !$hasEdit}
    <div class="masks-empty">{t('manualEdit.masks.openPhoto')}</div>
  {:else}
    {#if layers.length}
      <div class="mask-stack-heading"><MaskAddMenu onadd={add} labelKey="manualEdit.masks.newMask" /></div>
    {/if}
    {#if layers.length}
      <MaskStack
        bind:this={stackView}
        {rows}
        masks={layers}
        activeId={maskUiState.activeId}
        {statuses}
        onselect={activate}
        onupdate={update}
        ondelete={remove}
        onduplicate={duplicate}
        onmove={(id, targetId) => commit(moveMask(masks, id, targetId))}
        oncombine={(id, mode, type) => add(type, mode, id)}
      />
    {:else}
      <MaskCreateChoices onadd={add} />
    {/if}

    {#if previewError}
      <div class="mask-error" role="status">{t('manualEdit.masks.previewUnavailable')}</div>
    {/if}

    {#if depthNotice}
      <div class="mask-error" role="status">{depthNotice}</div>
    {/if}

    {#if unavailableReason}
      <div class="mask-error" role="status">{t('manualEdit.masks.selectionUnavailable')} {unavailableReason}</div>
    {/if}

    {#if producerFailure}
      <div class="mask-error" role="status">
        {t('manualEdit.masks.producerFailed')} {producerFailure}. {t('manualEdit.masks.retryHint')}
      </div>
    {/if}

    {#if overlayNotice}
      <div class="mask-notice" role="status">{overlayNotice}</div>
    {/if}

    {#if activeMask}
      {#key maskId(activeMask)}
        <MaskEditor
          mask={activeMask}
          {isComponent}
          onupdate={(path, value) => update(maskId(activeMask), path, value)}
          onreplace={(next) => commit(next)}
        />
      {/key}
    {/if}

  {/if}
</div>

<style>
  .masks-panel {
    display: grid;
    min-width: 0;
  }
  .mask-stack-heading {
    display: grid;
    padding: var(--space-xs) var(--space-sm);
  }
  .masks-empty,
  .mask-error,
  .mask-notice {
    padding: var(--space-md) var(--space-sm);
    color: var(--text-muted);
    font: var(--fs-xs) / 1.4 var(--mono);
    text-align: center;
  }
  .mask-error {
    padding-block: var(--space-xs);
    color: var(--error);
    border-top: 1px solid var(--border);
  }
  .mask-notice {
    padding-block: var(--space-xs);
    border-top: 1px solid var(--border);
  }
</style>
