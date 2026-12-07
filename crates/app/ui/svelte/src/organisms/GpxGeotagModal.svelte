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
  import { basename } from '../../shared/path.js';
  import { untrack, onDestroy } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import Input from '../atoms/Input.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import EditDialog from '../molecules/EditDialog.svelte';
  import GpxGeotagPreview from '../molecules/GpxGeotagPreview.svelte';
  import PhotoMap from '../molecules/PhotoMap.svelte';
  import { geometryBounds } from '../lib/photo-map-data.js';
  import { coreStore } from '../lib/store-bridge.js';
  import { t, selectGpxFiles } from '../lib/library-bridge.js';
  import {
    gpxGeotag, closeGpxGeotag, cancelQueuedGpxPreview, requestGpxPreview,
    cancelQueuedGpxGeometry, requestGpxGeometry, applyGeotag,
  } from '../lib/library/gpx-geotag.svelte.js';
  import { selectionList } from '../lib/library/library-selection.svelte.js';
  import { openSettingsAt } from '../lib/settings-anchor.js';

  let paths = $state([]);
  let cameraOffsetHours = $state(undefined);
  let correctionSeconds = $state(0);
  let toleranceSeconds = $state(60);
  let maxInterpolationGapSeconds = $state(300);
  let overwriteExistingGps = $state(false);
  let preview = $state.raw(null);
  let previewKey = $state('');
  let loading = $state(false);
  let picking = $state(false);
  let error = $state('');
  let showMap = $state(false);
  let mapSegments = $state.raw([]);
  let geometryLoading = $state(false);
  let geometryError = $state('');
  let focusedPhotoId = $state('');
  let geometryTruncated = $state(false);
  let trackRevision = $state('');
  let requestVersion = 0;
  let geometryVersion = 0;
  let geometryKey = '';
  let geometryRevision = $state('');

  const valid = $derived(
    cameraOffsetHours !== undefined && cameraOffsetHours !== '' &&
    Number.isFinite(cameraOffsetHours) && cameraOffsetHours >= -14 && cameraOffsetHours <= 14 &&
    Number.isInteger(cameraOffsetHours * 60) && Number.isInteger(correctionSeconds) &&
    Number.isInteger(toleranceSeconds) && toleranceSeconds >= 0 &&
    Number.isInteger(maxInterpolationGapSeconds) && maxInterpolationGapSeconds >= 1 && maxInterpolationGapSeconds <= 86400,
  );
  const request = $derived({
    paths: [...paths], photoIds: [...gpxGeotag.photoIds],
    cameraUtcOffsetMinutes: Math.round(Number(cameraOffsetHours) * 60),
    clockCorrectionSeconds: correctionSeconds,
    nearestToleranceSeconds: toleranceSeconds,
    maxInterpolationGapSeconds,
    overwriteExistingGps,
    includeTrackGeometry: false,
  });
  const mapPoints = $derived.by(() => !showMap || !preview ? [] :
    preview.photos.filter((photo) => photo.coordinates).map((photo) => ({ photoId: photo.photoId, ...photo.coordinates, count: 1 })));
  const displayedSegments = $derived(!trackRevision || trackRevision === geometryRevision ? mapSegments : []);
  const mapBounds = $derived(showMap ? geometryBounds(mapPoints, displayedSegments) : null);
  const requestKey = $derived(JSON.stringify(request));
  const canApply = $derived(
    valid && !loading && !picking && !gpxGeotag.busy && previewKey === requestKey && preview?.applicable > 0 &&
    (!geometryRevision || geometryRevision === preview.trackRevision),
  );

  $effect(() => {
    if (!gpxGeotag.open) return;
    void gpxGeotag.revision;
    untrack(() => {
      paths = [];
      cameraOffsetHours = undefined;
      correctionSeconds = 0;
      toleranceSeconds = 60;
      maxInterpolationGapSeconds = 300;
      overwriteExistingGps = false;
      error = '';
    });
  });

  $effect(() => {
    if (JSON.stringify(selectionList()) !== gpxGeotag.selectionKey && !gpxGeotag.busy) {
      closeGpxGeotag();
    }
  });

  onDestroy(() => {
    requestVersion += 1;
    geometryVersion += 1;
    cancelQueuedGpxPreview();
    cancelQueuedGpxGeometry();
  });

  $effect(() => {
    const opened = gpxGeotag.open;
    const key = requestKey;
    const ready = valid && paths.length > 0;
    const version = ++requestVersion;
    preview = null;
    previewKey = '';
    loading = false;
    cancelQueuedGpxPreview();
    if (!opened || !ready) return;
    loading = true;
    error = '';
    const snapshot = request;
    const timer = setTimeout(() => void requestPreview({ snapshot, key, version }), 200);
    return () => clearTimeout(timer);
  });

  async function requestPreview(job) {
    const { snapshot, key, version } = job;
    try {
      const result = await requestGpxPreview(snapshot);
      if (result && version === requestVersion) {
        preview = result;
        previewKey = key;
        trackRevision = result.trackRevision;
      }
    } catch (failure) {
      if (version === requestVersion) error = String(failure);
    } finally {
      if (version === requestVersion) loading = false;
    }
  }

  $effect(() => {
    const snapshot = [...paths];
    const gap = maxInterpolationGapSeconds;
    const key = JSON.stringify({ paths: snapshot, gap });
    const expectedRevision = trackRevision;
    const renderedRevision = untrack(() => geometryRevision);
    const changedGeometry = key !== geometryKey || (expectedRevision && expectedRevision !== renderedRevision);
    const version = ++geometryVersion;
    const shown = showMap;
    const opened = gpxGeotag.open;
    cancelQueuedGpxGeometry();
    if (changedGeometry) {
      geometryKey = key;
      geometryRevision = '';
      mapSegments = [];
      geometryTruncated = false;
    }
    geometryError = '';
    geometryLoading = false;
    if (!shown || !opened || !snapshot.length || !Number.isInteger(gap) || gap < 1 || gap > 86400) return;
    if (!changedGeometry && expectedRevision && expectedRevision === renderedRevision) return;
    geometryLoading = true;
    const timer = setTimeout(() => void (async () => {
      try {
        const result = await requestGpxGeometry(snapshot, gap);
        if (result && version === geometryVersion && (!expectedRevision || expectedRevision === trackRevision)) {
          mapSegments = result.trackSegments;
          geometryTruncated = result.trackGeometryTruncated;
          geometryRevision = result.trackRevision;
          if (preview && result.trackRevision !== preview.trackRevision) {
            preview = null;
            previewKey = '';
            error = t('catalog.gpxTrackChanged');
          }
        }
      } catch (failure) {
        if (version === geometryVersion) geometryError = String(failure);
      } finally {
        if (version === geometryVersion) geometryLoading = false;
      }
    })(), 200);
    return () => clearTimeout(timer);
  });

  async function chooseFiles() {
    if (picking || gpxGeotag.busy) return;
    picking = true;
    error = '';
    const revision = gpxGeotag.revision;
    try {
      const selected = await selectGpxFiles();
      if (gpxGeotag.open && revision === gpxGeotag.revision && selected?.length) {
        paths = [...new Set([...paths, ...selected])];
      }
    } catch (failure) {
      if (revision === gpxGeotag.revision) error = String(failure);
    } finally {
      picking = false;
    }
  }

  function privacySettings() {
    closeGpxGeotag();
    openSettingsAt('privacy');
  }

  async function apply() {
    if (!canApply) return;
    gpxGeotag.busy = true;
    error = '';
    try {
      await applyGeotag(preview);
      gpxGeotag.open = false;
      gpxGeotag.photoIds = [];
      gpxGeotag.selectionKey = '';
    } catch (failure) {
      error = String(failure);
    } finally {
      gpxGeotag.busy = false;
    }
  }
</script>

<EditDialog
  open={gpxGeotag.open}
  title={t('catalog.gpxAction')}
  kicker={t('catalog.selectionCount', { count: gpxGeotag.photoIds.length })}
  wide
  onclose={closeGpxGeotag}
>
  <div class="file-actions">
    <Button disabled={picking || gpxGeotag.busy} onclick={chooseFiles}>{t('catalog.gpxImport')}</Button>
    <Button variant="ghost" disabled={gpxGeotag.busy} onclick={privacySettings}>{t('settings.navPrivacy')}</Button>
  </div>
  <Button variant="ghost" size="sm" selected={showMap} onclick={() => (showMap = !showMap)} disabled={gpxGeotag.busy}>{t('catalog.viewMap')}</Button>
  {#if showMap}
    <div class="gpx-map"><PhotoMap points={mapPoints} segments={displayedSegments} initialBounds={mapBounds} active={$coreStore.currentSection === 'catalog'} allowOnlineMaps={$coreStore.settings.allowOnlineMaps === true} onselect={(id) => (focusedPhotoId = id)} /></div>
    {#if geometryLoading}<p class="status" role="status">{t('catalog.mapLoading')}</p>{/if}
    {#if geometryError}<p class="error" role="alert">{geometryError}</p>{/if}
    {#if geometryTruncated}<p class="status">{t('catalog.gpxTrackSimplified')}</p>{/if}
  {/if}
  {#if paths.length}
    <ul class="files">
      {#each paths as path (path)}
        <li><span title={path}>{basename(path)}</span><CloseButton
          label={t('catalog.gpxRemoveTrack')}
          disabled={gpxGeotag.busy}
          onclick={() => { if (!gpxGeotag.busy) paths = paths.filter((entry) => entry !== path); }}
        /></li>
      {/each}
    </ul>
  {/if}
  <div class="fields">
    <Input label={t('catalog.gpxCameraOffset')} type="number" min="-14" max="14" step="0.25" bind:value={cameraOffsetHours} disabled={gpxGeotag.busy} />
    <Input label={t('catalog.gpxClockCorrection')} type="number" step="1" bind:value={correctionSeconds} disabled={gpxGeotag.busy} />
    <Input label={t('catalog.gpxInterpolationGap')} type="number" min="1" max="86400" step="1" bind:value={maxInterpolationGapSeconds} disabled={gpxGeotag.busy} />
    <Input label={t('catalog.gpxTolerance')} type="number" min="0" step="1" bind:value={toleranceSeconds} disabled={gpxGeotag.busy} />
  </div>
  <Checkbox label={t('catalog.gpxOverwrite')} checked={overwriteExistingGps} disabled={gpxGeotag.busy} onchange={(event) => (overwriteExistingGps = event.currentTarget.checked)} />
  {#if loading}<p class="status" role="status">{t('catalog.gpxMatching')}</p>{/if}
  {#if preview && previewKey === requestKey}
    <GpxGeotagPreview {preview} {focusedPhotoId} />
    <p class="status">{t('catalog.gpxSummary', { matched: preview.matched, applicable: preview.applicable, total: preview.photos.length })}</p>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#snippet footer()}
    <Button variant="ghost" disabled={gpxGeotag.busy} onclick={closeGpxGeotag}>{t('common.cancel')}</Button>
    <Button variant="primary" disabled={!canApply} onclick={apply}>{t(gpxGeotag.busy ? 'catalog.gpxApplying' : 'catalog.gpxApply')}</Button>
  {/snippet}
</EditDialog>

<style>
  .file-actions { display: flex; flex-wrap: wrap; justify-content: space-between; gap: var(--space-xs); }
  .fields { display: grid; gap: var(--space-xs); }
  .gpx-map { height: calc(var(--space-xl) * 12); min-height: calc(var(--space-xl) * 8); }
  .files { display: grid; gap: var(--space-3xs); padding: 0; margin: 0; list-style: none; }
  li { display: flex; align-items: center; justify-content: space-between; gap: var(--space-sm); }
  li span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .status, .error, li { margin: 0; color: var(--text-muted); font: var(--fs-xs) / 1.5 var(--mono); }
  .error { color: var(--error); }
</style>
