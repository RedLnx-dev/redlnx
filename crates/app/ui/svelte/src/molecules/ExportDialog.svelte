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
  import { untrack } from 'svelte';
  import { ICONS } from '../../icons.js';
  import { openSettingsAt } from '../lib/settings-anchor.js';
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import FolderIcon from '../atoms/FolderIcon.svelte';
  import ExportPhotoSelection from './ExportPhotoSelection.svelte';
  import ExportRunProgress from './ExportRunProgress.svelte';
  import ExportNamingFields from './ExportNamingFields.svelte';
  import { manualEditStore } from '../lib/store-bridge.js';
  import {
    cancelExport,
    cancelMultiExport,
    exportMultiTarget,
    lastDir,
    pauseMultiExport,
    onPluginProgress,
    pickExportDir,
    pickSaveFile,
    rememberDir,
    showToast,
    t,
    warnDeviceNotices,
  } from '../lib/export-bridge.js';
  import { libraryAssetAvailability } from '../lib/library-bridge.js';
  import { setAssetAvailability } from '../lib/library/library-availability.svelte.js';
  import { executeExport, warnOlderRender } from '../lib/export-runner.js';
  import {
    DEFAULT_COLLISION_SUFFIX,
    effectiveMaxFileSizeKb,
    formatSupportsQuality,
    formatTakesPlugins,
    formatTakesWatermark,
    loadExportOptions,
    loadWatermarkSelection,
    saveExportOptions,
    saveWatermarkSelection,
  } from '../lib/export-options.js';
  import {
    allExportPresets,
    deleteExportPreset,
    findExportPreset,
    saveExportPreset,
  } from '../lib/export-presets.js';
  import {
    buildMultiTargets,
    selectedExportPresets,
    loadMultiSelection,
    saveMultiSelection,
  } from '../lib/export-multi.js';
  import ExportTargetPicker from './ExportTargetPicker.svelte';
  import ExportRunRecap from './ExportRunRecap.svelte';
  import {
    DEFAULT_EXPORT_TEMPLATE,
    buildExportNames,
    extensionForFormat,
    previewCollisionName,
  } from '../lib/export-filename.js';
  import ExportOptionsFields from './ExportOptionsFields.svelte';
  import ExportWatermarkRow from './ExportWatermarkRow.svelte';
  import ExportPlugins from './ExportPlugins.svelte';
  import ModalShell from './ModalShell.svelte';
  import './export-dialog.css';

  // `page`: embedded in the Export page, which queues what `prepare` returns.
  // Only there: XMP and `advanced` (with `denoise`, which needs the
  // multi-target run).
  let { open = false, photos = [], source = 'library', page = false, denoise = false, styleOverwriteNote = '', advanced, onexport, onclose } = $props();

  export function currentFormat() {
    return format;
  }

  // Ask now what a queued run needs (plugin consent, destination, photos on
  // disk); the run snapshots the settings and starts in turn.
  export async function prepare() {
    if (choosing || authorizing || !count) return null;
    authorizing = true;
    try {
      if (!(await pluginFields?.authorize(runPresets.flatMap((preset) => (formatTakesPlugins(preset.options.format) ? preset.options.plugins || [] : []))))) return null;
      if (!destination) await chooseDestination();
      if (!destination) return null;
      if (!(await selectionIsAvailable())) return null;
      return {
        total: fileCount,
        multi: usesMultiPath,
        formats: runPresets.map((preset) => preset.options.format.toUpperCase()).join(' / '),
        run: usesMultiPath ? multiJob() : singleJob(),
      };
    } finally {
      authorizing = false;
    }
  }

  // A hot folder exports with the settings of this moment into a folder chosen
  // now; its photos keep their own names.
  export async function hotFolderRequest() {
    const presetsNow = runPresets;
    if (!(await pluginFields?.authorize(presetsNow.flatMap((preset) => (formatTakesPlugins(preset.options.format) ? preset.options.plugins || [] : []))))) return null;
    const outputDirectory = await pickExportDir(lastDir('export.single'));
    if (!outputDirectory) return null;
    return $state.snapshot({
      photos: [],
      outputDirectory,
      targets: buildMultiTargets({ presets: presetsNow, rows: [], nameTemplate, separateFolders, unmarkedIds })
        .map((target) => ({ ...target, outputNames: null })),
      lrSeamV1: $manualEditStore.lrSeamV1 === true,
      watermarkName: watermarkName || null,
      denoise,
      existingFiles,
      collisionSuffix: existingFiles === 'suffix' && collisionSuffix ? collisionSuffix : null,
    });
  }

  let format = $state('jpg');
  let quality = $state(92);
  let maxFileSizeKb = $state(0);
  let maxDimension = $state(0);
  let resolutionDpi = $state(300);
  let outputProfile = $state('srgb');
  let embedMetadata = $state(true);
  let nameTemplate = $state(DEFAULT_EXPORT_TEMPLATE);
  let existingFiles = $state('unique');
  let collisionSuffix = $state(DEFAULT_COLLISION_SUFFIX);
  let watermarkName = $state('');
  let plugins = $state([]);
  let pluginFields = $state(null);
  let unmarkedIds = $state([]);
  let presets = $state(allExportPresets());
  let checkedIds = $state([]);
  // The settings of the dialog are an output of their own beside the ticked
  // recipes, and the only one while none is ticked.
  let withCurrent = $state(true);
  let moreOpen = $state(false);
  let separateFolders = $state(true);
  let exporting = $state(false);
  let paused = $state(false);
  let progress = $state(null);
  let pluginProgress = $state(null);
  let result = $state(null);
  let missingTargets = $state([]);
  let destination = $state('');
  let choosing = $state(false);
  let authorizing = $state(false);
  let cancelRequested = $state(false);

  const manualPath = $derived($manualEditStore.photoPath || '');
  const openPhotoOnly = $derived(source === 'manual' && !photos.length);
  const paths = $derived(
    openPhotoOnly
      ? [manualPath].filter(Boolean)
      : photos.map((photo) => (typeof photo === 'string' ? photo : photo?.path)).filter(Boolean),
  );
  const count = $derived(paths.length);
  // A JPEG/PNG/TIFF is already display-referred: the backend refuses scene-linear output for it.
  const sceneLinear = $derived(!(openPhotoOnly && $manualEditStore.renderedSource));
  $effect(() => {
    if (!sceneLinear && format === 'tiff32f') format = 'tiff';
  });
  const rows = $derived(
    openPhotoOnly ? paths : photos.filter((photo) => photo && typeof photo === 'object'),
  );
  // A virtual copy shares the photo's path; its id is what makes it export as itself.
  const copyId = (row) => (row?.variant_kind && row.variant_kind !== 'master' ? String(row.variant_id || '') : '');
  const variantIds = $derived(rows.length === count ? rows.map((row) => copyId(row) || null) : null);
  const namePreview = $derived(
    count
      ? buildExportNames(nameTemplate, rows.length === count ? rows : paths, {
          extension: extensionForFormat(format),
          preset: '',
        })[0]
      : '',
  );
  const collisionPreview = $derived(
    existingFiles === 'suffix'
      ? previewCollisionName(
          !usesMultiPath && destination ? basename(destination) : namePreview,
          collisionSuffix,
        )
      : '',
  );
  // The pick survives a switch to TIFF32f; only the run drops it.
  const runPlugins = $derived(formatTakesPlugins(format) ? plugins : []);
  const currentOptions = $derived({
    format,
    quality,
    maxFileSizeKb,
    maxDimension,
    resolutionDpi,
    outputProfile,
    embedMetadata,
    nameTemplate,
    existingFiles,
    collisionSuffix,
    plugins: runPlugins,
  });
  const selectedPresets = $derived(selectedExportPresets({ presets, checkedIds, activeId: '', currentOptions }));
  const currentOn = $derived(withCurrent || !selectedPresets.length);
  $effect(() => {
    if (!selectedPresets.length) withCurrent = true;
  });
  const runPresets = $derived([
    ...(currentOn ? [{ id: 'current', name: t('post.exportSetCurrent'), options: currentOptions }] : []),
    ...selectedPresets,
  ]);
  const fileCount = $derived(count * runPresets.length);
  // The single-file run exports the dialog's settings: a lone recipe goes
  // through the multi-target one, which carries its options.
  const usesMultiPath = $derived(runPresets.length > 1 || count > 1 || denoise || !currentOn);
  const markable = $derived(runPresets.some((preset) => formatTakesWatermark(preset.options.format)));
  // The rows keep the dialog's measure; past it plus a column for Advanced,
  // the page shows the two side by side.
  const WIDE_REM = 84;
  let fieldsWidth = $state(0);
  const wide = $derived(page && fieldsWidth >= WIDE_REM * parseFloat(getComputedStyle(document.documentElement).fontSize));
  $effect(() => { if (!usesMultiPath) { void format; void nameTemplate; } destination = ''; });
  const title = $derived(
    t(count === 1 ? 'post.exportDialogTitleOne' : 'post.exportDialogTitleMany', { count }),
  );
  const fileLabel = $derived(
    count === 1
      ? basename(paths[0])
      : t('post.exportDialogSelection', { count }),
  );

  $effect(() => {
    if (!open) return;
    untrack(() => {
    applyOptions(loadExportOptions());
    watermarkName = loadWatermarkSelection();
    presets = allExportPresets();
    const selection = loadMultiSelection();
    checkedIds = selection.presetIds.filter((id) => findExportPreset(id));
    withCurrent = selection.current;
    separateFolders = selection.separateFolders;
    unmarkedIds = selection.unmarkedIds;
    progress = null;
    paused = false;
    result = null;
    missingTargets = [];
    destination = '';
    cancelRequested = false;
    });
  });

  $effect(() => {
    if (!open) return;
    saveExportOptions({
      format,
      quality,
      maxFileSizeKb,
      maxDimension,
      resolutionDpi,
      outputProfile,
      embedMetadata,
      nameTemplate,
      existingFiles,
      collisionSuffix,
      plugins,
    });
    saveWatermarkSelection(watermarkName);
    saveMultiSelection({ presetIds: checkedIds, current: withCurrent, separateFolders, unmarkedIds });
  });

  function applyOptions(options) {
    format = options.format === 'xmp' && !page ? 'jpg' : options.format;
    quality = options.quality;
    maxFileSizeKb = options.maxFileSizeKb ?? 0;
    maxDimension = options.maxDimension;
    resolutionDpi = options.resolutionDpi;
    outputProfile = options.outputProfile;
    embedMetadata = options.embedMetadata;
    nameTemplate = options.nameTemplate ?? DEFAULT_EXPORT_TEMPLATE;
    existingFiles = options.existingFiles ?? 'unique';
    collisionSuffix = options.collisionSuffix ?? DEFAULT_COLLISION_SUFFIX;
    plugins = options.plugins || [];
  }

  // A recipe is the dialog's settings under a name.
  function storePreset(name) {
    const saved = saveExportPreset(name, currentOptions);
    if (saved) presets = allExportPresets();
    return saved;
  }

  function dropPreset(id) {
    deleteExportPreset(id);
    presets = allExportPresets();
    checkedIds = checkedIds.filter((entry) => entry !== id);
  }

  function updateProgress(payload) {
    progress = {
      completed: Number(payload.completed || 0),
      failed: Number(payload.failed || 0),
      total: Number(payload.total || fileCount),
      currentFile: payload.current_file || '',
      status: payload.status || 'encoding',
    };
  }

  async function chooseDestination() {
    if (choosing || exporting) return;
    choosing = true;
    try {
      if (usesMultiPath) {
        const path = await pickExportDir(lastDir('export.single'));
        if (path) { destination = path; rememberDir('export.single', path); }
      } else {
        const picked = await pickSaveFile(lastDir('export.single'), namePreview, extensionForFormat(format));
        if (picked?.path) { destination = picked.path; rememberDir('export.single', picked.dir); }
      }
    } catch (error) { showToast(String(error), 'error'); }
    finally { choosing = false; }
  }

  async function selectionIsAvailable() {
    const libraryTargets = photos.filter((photo) => photo?.asset_id);
    if (!libraryTargets.length) return true;
    const availability = await libraryAssetAvailability(
      libraryTargets.map((photo) => String(photo.asset_id)),
    ).catch(() => []);
    setAssetAvailability(availability);
    const unavailable = new Set(
      availability.filter((row) => row.state !== 'available').map((row) => row.asset_id),
    );
    missingTargets = libraryTargets.filter((photo) => unavailable.has(photo.asset_id));
    if (!missingTargets.length) return true;
    result = { error: t('catalog.sourceMissing', { path: missingTargets[0].path }), missing: true };
    return false;
  }

  // The runs below take the settings as they are when built.
  function multiJob() {
    const args = $state.snapshot({
      photos: paths,
      variantIds,
      outputDirectory: destination,
      targets: buildMultiTargets({
        presets: runPresets,
        rows: rows.length === count ? rows : paths,
        nameTemplate,
        separateFolders,
        unmarkedIds,
      }),
      lrSeamV1: $manualEditStore.lrSeamV1 === true,
      watermarkName,
      denoise,
      existingFiles,
      collisionSuffix: existingFiles === 'suffix' && collisionSuffix ? collisionSuffix : null,
    });
    rememberDir('export.single', destination);
    return async (onprogress) => {
      showToast(t('manualEdit.toolbar.exporting'), 'info');
      const report = await exportMultiTarget({ ...args, onprogress });
      const skipped = Number(report?.skipped || 0);
      showToast(
        t('post.exportDialogDone', {
          count: report?.successful || 0,
          failed: report?.failed || 0,
        }) + (skipped ? t('post.exportRecapSkipped', { count: skipped }) : ''),
        report?.failed ? 'error' : 'success',
      );
      warnOlderRender(report);
      await warnDeviceNotices();
      return report;
    };
  }

  function singleJob() {
    const args = $state.snapshot({
      paths,
      variantId: variantIds?.[0] || null,
      photos: rows,
      nameTemplate,
      presetName: '',
      watermarkName,
      existingFiles,
      collisionSuffix: existingFiles === 'suffix' && collisionSuffix ? collisionSuffix : null,
      destination,
      options: {
        format,
        quality,
        maxFileSizeKb: effectiveMaxFileSizeKb(format, maxFileSizeKb),
        maxDimension: maxDimension > 0 ? maxDimension : null,
        resolutionDpi,
        outputProfile,
        embedMetadata,
        plugins: runPlugins,
      },
    });
    return (onprogress, onstart) => executeExport({ ...args, onprogress, onstart });
  }

  async function runMulti() {
    if (!destination) return null;
    const start = multiJob();
    exporting = true;
    paused = false;
    result = null;
    updateProgress({ total: fileCount });
    try {
      return await start(updateProgress);
    } catch (error) {
      showToast(String(error), 'error');
      return { error: String(error) };
    } finally {
      exporting = false;
      paused = false;
    }
  }

  async function runExport() {
    if (exporting || choosing || authorizing || !count) return;
    authorizing = true;
    try {
      if (!(await pluginFields?.authorize(runPresets.flatMap((preset) => (formatTakesPlugins(preset.options.format) ? preset.options.plugins || [] : []))))) return;
      if (!destination) await chooseDestination();
      if (!destination) return;
      cancelRequested = false;
      if (!(await selectionIsAvailable())) return;
      pluginProgress = null;
      const stopPluginProgress = await onPluginProgress((update) => { pluginProgress = update; });
      try {
        if (usesMultiPath) {
          const report = await runMulti();
          authorizing = false;
          finishExport(report);
          return;
        }
        let completed;
        try {
          completed = await singleJob()(updateProgress, () => {
            exporting = true;
            result = null;
            progress = null;
          });
        } finally {
          exporting = false;
        }
        authorizing = false;
        finishExport(completed);
      } finally {
        stopPluginProgress();
        pluginProgress = null;
      }
    } finally {
      authorizing = false;
    }
  }

  function finishExport(report) {
    if (!report) return;
    result = report;
    if (!report.error && !report.failed && !cancelRequested && report.successful >= fileCount) close();
  }

  async function togglePause() {
    try { await pauseMultiExport(!paused); paused = !paused; }
    catch (error) { showToast(String(error), 'error'); }
  }

  async function stopRun() {
    try {
      const accepted = await (usesMultiPath ? cancelMultiExport() : cancelExport());
      if (accepted) cancelRequested = true;
      else showToast(t('workbench.cancelUnavailable'), 'info');
    } catch (error) { showToast(String(error), 'error'); }
  }

  function close() {
    if (!exporting && !authorizing) onclose?.();
  }

  function openWatermarkPanel() {
    close();
    openSettingsAt('watermarks');
  }
</script>

{#if page}
  <section class="export-dialog export-dialog-page" aria-labelledby="export-dialog-title">
    {@render content()}
  </section>
{:else}
  <ModalShell
    {open}
    overlayClass="export-dialog-overlay"
    dialogClass="export-dialog"
    labelledby="export-dialog-title"
    onclose={close}
    onconfirm={runExport}
    closeOnBackdrop={!exporting && !authorizing}
    closeOnEscape={!exporting && !authorizing}
    usePortal
  >
    {@render content()}
  </ModalShell>
{/if}

{#snippet content()}
  <header>
    <div>
      <h2 id="export-dialog-title">{title}</h2>
    </div>
    {#if !page}<CloseButton label={t('common.close')} disabled={exporting || authorizing} onclick={close} />{/if}
  </header>

  {#if result && !exporting}<div class="export-feedback">
    {#if result?.error}
      <div class="export-result-action">
        <p class="export-result error">{result.error}</p>
        {#if result.missing}
          <Button
            variant="secondary"
            onclick={() =>
              window.dispatchEvent(
                new CustomEvent('redlnx:library-file-action', {
                  detail: { mode: 'relocate', targets: missingTargets },
                }),
              )}
          >
            {t('catalog.relocateAction')}
          </Button>
        {/if}
      </div>
    {:else if result?.targets}
      <section class="export-section">
        <h3>{t('post.exportSectionRecap')}</h3>
        <ExportRunRecap tr={t} report={result} />
      </section>
    {:else if result}
      <p class="export-result">
        {t('post.exportDialogDone', { count: result.successful, failed: result.failed })}{result.skipped ? t('post.exportRecapSkipped', { count: result.skipped }) : ''}
      </p>
    {/if}
  </div>{/if}

  <div class="export-body">
    {#if !exporting}<ExportPhotoSelection photos={rows.length === count ? rows : paths} label={fileLabel} tr={t} />{/if}
    {#if exporting}
      <ExportRunProgress {progress} {pluginProgress} {paths} total={fileCount} {paused} cancelling={cancelRequested} />
    {/if}
    <fieldset class:wide disabled={exporting || choosing || authorizing} hidden={exporting} bind:clientWidth={fieldsWidth}>
      <!-- What every export sets, one row each; the rest waits under Advanced. -->
      <div class="export-fields">
        <span class="export-label">{t('workbench.destination')}</span>
        <button type="button" class="destination-tile" class:is-set={Boolean(destination)} disabled={choosing} onclick={chooseDestination}>
          <span class="destination-icon"><FolderIcon size={16} /></span>
          <span class="destination-path" title={destination}>{destination || t(usesMultiPath ? 'workbench.exportChooseFolder' : 'workbench.exportChooseFile')}</span>
          <span class="browse-label">{t('workbench.browse')}</span>
        </button>

        <ExportOptionsFields
          tr={t}
          bind:format
          bind:quality
          bind:maxFileSizeKb
          bind:maxDimension
          bind:resolutionDpi
          bind:outputProfile
          showQuality={formatSupportsQuality(format)}
          {sceneLinear}
          xmp={page}
          off={!currentOn}
        />

        <span class="export-label">{t('workbench.exportFileNames')}</span>
        <div class="export-control">
          <ExportNamingFields tr={t} bind:template={nameTemplate} preview={!usesMultiPath && destination ? basename(destination) : namePreview} />
        </div>

        <span class="export-label">{t('workbench.exportExistingFiles')}</span>
        <div class="export-control">
          <select
            class="kit-select"
            aria-label={t('workbench.exportExistingFiles')}
            bind:value={existingFiles}
          >
            <option value="unique">{t('workbench.exportExistingUnique')}</option>
            <option value="suffix">{t('workbench.exportExistingSuffix')}</option>
            <option value="overwrite">{t('workbench.exportExistingOverwrite')}</option>
            <option value="skip">{t('workbench.exportExistingSkip')}</option>
          </select>
          {#if existingFiles === 'suffix'}
            <input
              class="form-input collision-suffix"
              type="text"
              maxlength="64"
              placeholder={DEFAULT_COLLISION_SUFFIX}
              aria-label={t('workbench.exportCollisionSuffix')}
              bind:value={collisionSuffix}
              spellcheck="false"
            />
            {#if collisionPreview}<output class="collision-preview" aria-live="polite">{collisionPreview}</output>{/if}
          {/if}
        </div>

        <span class="export-label">{t('post.exportAs')}</span>
        <div class="export-control">
          <ExportTargetPicker
            tr={t} {presets} bind:checkedIds bind:separateFolders bind:unmarkedIds
            currentLabel={t('post.exportSetCurrent')} {currentOn} oncurrent={() => { if (selectedPresets.length) withCurrent = !withCurrent; }}
            headline={t('post.exportSummaryHeadline', { photos: count, recipes: runPresets.length, files: fileCount })}
            watermarked={Boolean(watermarkName)} onsave={storePreset} ondelete={dropPreset}
          />
        </div>
      </div>

      <!-- The same rows, for what an export seldom changes. A page wide enough
           shows them beside the others, always. -->
      <button type="button" class="export-more-toggle" aria-expanded={moreOpen} aria-controls="export-more" onclick={() => (moreOpen = !moreOpen)}>
        <span class="export-more-chevron" class:open={moreOpen} aria-hidden="true">{@html ICONS.chevronRight(10)}</span>
        <span>{t('train.setupAdvanced')}</span>
        <span class="export-more-values">{markable ? watermarkName : ''}</span>
      </button>
      <div id="export-more" class="export-fields export-more" hidden={!(wide || moreOpen)}>
        <span class="export-label">{t('post.exportSectionOutput')}</span>
        <div class="export-control">
          <Checkbox label={t('post.exportMetadata')} checked={embedMetadata} onchange={(event) => (embedMetadata = event.currentTarget.checked)} />
        </div>
        {#if markable}
          <span class="export-label">{t('settings.watermark')}</span>
          <div class="export-control">
            <ExportWatermarkRow tr={t} bind:selected={watermarkName} onedit={openWatermarkPanel} />
          </div>
        {/if}
        <ExportPlugins bind:this={pluginFields} bind:plugins {open} available={formatTakesPlugins(format)} tr={t} />
        {#if advanced}{@render advanced()}{/if}
      </div>
    </fieldset>
  </div>

  <footer>
    {#if !exporting}
      <div class="export-ready">
        <b>{t(fileCount === 1 ? 'workbench.exportOneFileReady' : 'workbench.exportFilesReady', { count: fileCount })}</b>
        <span>{runPresets.map((preset) => preset.options.format.toUpperCase()).join(' / ')}</span>
        {#if styleOverwriteNote}<span class="export-overwrite" role="status">{styleOverwriteNote}</span>{/if}
      </div>
    {/if}
    {#if exporting && usesMultiPath}
      <Button variant="ghost" onclick={togglePause}>
        {paused ? t('post.exportResume') : t('post.exportPause')}
      </Button>
      <Button variant="secondary" disabled={cancelRequested} onclick={stopRun}>{t('common.cancel')}</Button>
    {:else if exporting}
      <Button variant="secondary" disabled={cancelRequested} onclick={stopRun}>{t('common.cancel')}</Button>
    {:else if !page}
      <Button variant="ghost" onclick={close}>{t('common.cancel')}</Button>
    {/if}
    {#if !exporting}<Button variant="primary" size="lg" disabled={choosing || authorizing || !count} onclick={page ? onexport : runExport}>
      <svg viewBox="0 0 16 16" stroke-width="1.4" aria-hidden="true">
        <path d="M8 2v8m0 0 3-3m-3 3L5 7M3 13.5h10" />
      </svg>
      {t('post.exportAction')}
    </Button>{/if}
  </footer>
{/snippet}

<style>
  .export-section {
    display: grid;
    align-content: start;
    gap: var(--space-sm);
    min-width: 0;
  }

  .export-more-toggle {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    min-height: var(--hit-min);
    padding: var(--space-sm) 0 0;
    border: 0;
    border-top: 1px solid var(--border);
    border-radius: 0;
    background: none;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-align: left;
  }

  .export-more-toggle:hover {
    color: var(--text-bright);
  }

  .export-more-chevron {
    display: inline-flex;
    transition: transform var(--dur-press) var(--ease-out);
  }

  .export-more-chevron.open {
    transform: rotate(90deg);
  }

  .export-more-values {
    font: 500 var(--fs-xs) / 1 var(--mono);
    text-transform: none;
  }

  /* Side by side: the rule between the two sets of rows turns upright, and
     nothing folds what is always shown. */
  fieldset.wide {
    grid-template-columns: minmax(0, 64rem) minmax(0, 1fr);
    align-items: start;
    gap: var(--space-xl);
  }

  .wide .export-more-toggle {
    display: none;
  }

  .wide .export-more {
    padding-left: var(--space-xl);
    border-left: 1px solid var(--border);
  }

  /* 24 px tall to press (WCAG 2.5.8); the negative margin gives the padding back. */
  .export-section h3 {
    margin: var(--hit-inset) 0;
    padding-block: var(--hit-pad);
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .export-ready {
    display: grid;
    gap: var(--space-3xs);
    margin-right: auto;
    font-size: var(--fs-xs);
  }
  .export-ready span { color: var(--text-muted); font-size: var(--fs-2xs); }
  .export-ready .export-overwrite { color: var(--warning); }
  .collision-suffix { width: calc(var(--space-xl) * 4); }
  .collision-preview { min-width: 0; overflow-wrap: anywhere; color: var(--text-muted); font-size: var(--fs-xs); }
</style>
