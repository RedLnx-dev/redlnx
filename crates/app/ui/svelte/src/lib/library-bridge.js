// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

// IPC bridge for the Library (Collection) island: thin wrappers over the
// `library_*` commands plus the SAME thumbnail flow the cull/batch grids use.
import { invoke, listen } from '../../core/tauri.js';
import { PreviewPurpose } from '../../core/preview-tier-budget.js';
import {
  forgetStoredPreviews,
  getStoredPreviewUrl,
  reloadStoredPreview,
  loadPhotoPreviews,
  loadStoredPreview,
} from '../../shared/previews.js';
import { libraryPreviewKey, previewVariantId, reloadLibraryPreviews } from './library-preview-store.js';

export { previewVariantId, reloadLibraryPreviews };
export { t } from './i18n.js';
export { getLanguage } from '../../i18n/index.js';
export { lastDir, rememberDir } from '../../core/last-dir.js';
export { showToast } from '../../shared/toast.js';
export { revealPath } from '../../shared/reveal-path.js';
export { invoke, listen };
export { basename } from '../../shared/path.js';
export { PreviewPurpose, loadPhotoPreviews };
export {
  folderSummary,
  folderSummaryCached,
  folderSummaryScans,
  invalidateFolderSummary,
} from '../../shared/folder-summary.js';

// The active workspace narrows every library query: it is set here, once,
// instead of at each caller (library-workspace.svelte.js registers it).
let facetScope = (facets) => facets;
export function setFacetScope(scope) {
  facetScope = scope;
}

export const libraryStatus = () => invoke('library_status');
export const libraryBuckets = (facets = null, granularity = null, direction = null) =>
  invoke('library_buckets', { facets: facetScope(facets), granularity, direction });
export const libraryBucketAssets = (yearMonth, cursor = null, limit = null, facets = null, direction = null) =>
  invoke('library_bucket_assets', { yearMonth, cursor, limit, facets: facetScope(facets), direction });
export const libraryImportMany = (paths) => invoke('library_import_lrcats', { paths });
export const librarySearch = (
  text,
  facets = null,
  limit = null,
  sort = null,
  offset = null,
  includeTotal = false,
) => invoke('library_search', { text, facets: facetScope(facets), limit, sort, offset, includeTotal });
export const libraryScopePosition = (facets, sort, path) =>
  invoke('library_scope_position', { facets: facetScope(facets), sort, path });
export const libraryCollectionTree = () => invoke('library_collection_tree');
let collectionCardsInFlight = null;
export async function libraryCollectionCards() {
  if (collectionCardsInFlight) return collectionCardsInFlight;
  collectionCardsInFlight = invoke('library_collection_cards');
  try {
    return await collectionCardsInFlight;
  } finally {
    collectionCardsInFlight = null;
  }
}
export const pickSaveFile = (startDir, fileName, extension) =>
  invoke('select_save_file', { startDir, fileName, extension });
export const libraryCatalogSources = () => invoke('library_catalog_sources');
export const libraryInspectLrcat = (path) => invoke('library_inspect_lrcat', { path });
export const libraryImportLrcatScoped = (request) =>
  invoke('library_import_lrcat_scoped', { request });
export const libraryPrepareLrcatSync = (sourceId) =>
  invoke('library_prepare_lrcat_sync', { sourceId });
export const libraryApplyLrcatSync = (runId, selection) =>
  invoke('library_apply_lrcat_sync', { runId, selection });
export const libraryCancelLrcatSync = (runId) => invoke('library_cancel_lrcat_sync', { runId });
export const libraryUndoLastLrcatSync = (sourceId) =>
  invoke('library_undo_last_lrcat_sync', { sourceId });
export const libraryFacetVocab = () => invoke('library_facet_vocab');
export const librarySmartSave = (name, ir = null) =>
  invoke('library_smart_collection_save', { name, ir });
export const librarySmartUpdate = (id, ir) => invoke('library_smart_collection_update', { id, ir });
export const librarySmartRun = (
  id,
  limit = null,
  sort = null,
  offset = null,
  includeTotal = false,
) => invoke('library_smart_collection_run', { id, limit, sort, offset, includeTotal });
export const selectPhotoSources = (directory, startDir = null) =>
  invoke('select_photo_sources', { directory, startDir });
export const selectFolder = (startDir = null) => invoke('select_folder', { startDir });
export const importListDir = (path) => invoke('import_list_dir', { path });
export const importDirExists = (path) => invoke('import_dir_exists', { path });
export const importCreateFolder = (parent, name) =>
  invoke('import_create_folder', { parent, name });
export const importRenameFolder = (path, name) => invoke('import_rename_folder', { path, name });
// Renames one catalogued photo on disk with its sidecars and pair partner;
// `name` is the whole new file name, extension unchanged.
export const libraryRenamePhoto = (assetId, name) =>
  invoke('library_rename_photo', { assetId, name });
// The same for several photos, as one undoable operation. Resolves to the
// photos renamed and the reason each other one kept its name.
export const libraryRenamePhotos = (names) => invoke('library_rename_photos', { names });
export const libraryImportInspect = (path) => invoke('library_import_inspect', { path });
export const libraryImportScan = (paths, sort) => invoke('library_import_scan', { paths, sort });
export const libraryImportScanCancel = () => invoke('library_import_scan_cancel');
export const libraryImportPage = (preflightId, sort, offset) =>
  invoke('library_import_page', { preflightId, sort, offset });
export const libraryImportDuplicateScan = (preflightId) =>
  invoke('library_import_duplicate_scan', { preflightId });
export const libraryImportDates = (preflightId) => invoke('library_import_dates', { preflightId });
export const libraryImportDeveloped = (preflightId) =>
  invoke('library_import_developed', { preflightId });
export const libraryImportStart = (request) => invoke('library_import_start', { request });
export const libraryImportPause = () => invoke('library_import_pause');
export const libraryImportResume = (jobId = null) =>
  invoke('library_import_resume', { jobId });
export const suppressMediaDevice = (deviceId) => invoke('suppress_media_device', { deviceId });
export const libraryImportJobPhotos = (jobId) => invoke('library_import_job_photos', { jobId });
export const listAvailableStyles = () => invoke('get_available_styles');
export const autoCullAssist = (paths) => invoke('auto_cull_assist', { paths });
export const analyzeCull = (photos) => invoke('analyze_cull_batch', { photos });
export function onCullProgress(run) {
  return listen('cull-progress', (event) => run(event.payload || {}));
}
export const autoCropSetWorkingSet = (paths) => invoke('auto_crop_set_working_set', { paths });
export const saveCullRatings = (items) => invoke('save_cull_ratings', { items });
export const recordCullChoices = (items) => invoke('record_cull_choices', { items });
// Always scoped to the gesture's paths (collection / import batch).
export const librarySemanticStart = (paths) => invoke('library_semantic_start', { paths });
export const libraryIngestStart = () => invoke('library_ingest_start');
export const libraryIngestPause = () => invoke('library_ingest_pause');
export const libraryIngestProgress = () => invoke('library_ingest_progress');
export const libraryThumbnail = (assetId, priority = 'background', isCurrent, variantId = null) =>
  loadStoredPreview(
    libraryPreviewKey(assetId, 'grid', variantId),
    'library_thumbnail',
    variantId ? { assetId, variantId } : { assetId },
    'image/webp',
    priority,
    isCurrent,
  );
export const libraryThumbnailUrl = (assetId, variantId = null) =>
  getStoredPreviewUrl(libraryPreviewKey(assetId, 'grid', variantId));
const importThumbKey = (path) => `import:${path}`;
export const importThumbnail = (path, priority = 'visible', isCurrent) =>
  loadStoredPreview(
    importThumbKey(path),
    'load_embedded_preview_jpeg',
    { path, purpose: PreviewPurpose.Import },
    'image/jpeg',
    priority,
    isCurrent,
  );
export const importThumbnailUrl = (path) => getStoredPreviewUrl(importThumbKey(path));
export const libraryPreviewLarge = (assetId, priority = 'interactive', isCurrent, variantId = null) =>
  loadStoredPreview(
    libraryPreviewKey(assetId, 'viewer', variantId),
    'library_preview_large',
    variantId ? { assetId, variantId } : { assetId },
    'image/webp',
    priority,
    isCurrent,
  );
export const libraryPreviewLargeUrl = (assetId, variantId = null) =>
  getStoredPreviewUrl(libraryPreviewKey(assetId, 'viewer', variantId));
export const libraryFaceCrop = (detectionId, isCurrent) =>
  loadStoredPreview(`face:${detectionId}`, 'library_people_face_crop', { detectionId }, 'image/webp', 'visible', isCurrent);
export const libraryFaceCropUrl = (detectionId) => getStoredPreviewUrl(`face:${detectionId}`);
// After the face became a cover its crop was cut again, sharp: the one on
// screen follows.
export const reloadLibraryFaceCrop = (detectionId) =>
  reloadStoredPreview(`face:${detectionId}`, 'library_people_face_crop', { detectionId }, 'image/webp');
export const forgetFaceCrops = () => forgetStoredPreviews('face:');
export const libraryPreviewFull = (assetId, path) =>
  loadStoredPreview(
    libraryPreviewKey(assetId, 'full-zoom'),
    'load_embedded_preview_jpeg',
    { path, purpose: PreviewPurpose.FullZoom },
    'image/jpeg',
    'interactive',
  );
export const libraryPreviewFullUrl = (assetId) =>
  getStoredPreviewUrl(libraryPreviewKey(assetId, 'full-zoom'));
export const libraryAssetDetails = (assetId) => invoke('library_asset_details', { assetId });
/// Whether `error` is that call's answer for a photo no longer in the catalog.
export const isMissingAsset = (error) => String(error?.message ?? error).includes('asset not found');
export const libraryAssetDetailsForPath = (path) =>
  invoke('library_asset_details_for_path', { path });
export const libraryAssetAvailability = (assetIds) =>
  invoke('library_asset_availability', { assetIds });
export const librarySetVariantGrading = (variantId, rating, pickStatus, colorLabel) =>
  invoke('library_set_variant_grading', { variantId, rating, pickStatus, colorLabel });
export const libraryVolumeAvailability = () => invoke('library_volume_availability');
export const libraryVolumeSpace = (paths) => invoke('library_volume_space', { paths });
export const libraryMissingScanStart = () => invoke('library_missing_scan_start');
export const libraryMissingScanCancel = () => invoke('library_missing_scan_cancel');
export const libraryMissingScanProgress = () => invoke('library_missing_scan_progress');
export const libraryMissingGroups = () => invoke('library_missing_groups');
export const catalogCompactEstimate = () => invoke('catalog_compact_estimate');
export const catalogCompact = (tables) => invoke('catalog_compact', { tables });
export const libraryAssetDiskUsage = (assetIds) =>
  invoke('library_asset_disk_usage', { assetIds });
export const libraryDeleteFromDisk = (assetIds, permanent = false) =>
  invoke('library_delete_from_disk', { assetIds, permanent });
export const libraryTrashStatus = (directory = null) =>
  invoke('library_trash_status', { directory });
export const libraryTrashRestore = (directory = null) =>
  invoke('library_trash_restore', { directory });
export const libraryTrashPurge = (directory = null) =>
  invoke('library_trash_purge', { directory });
export const libraryRelocatePreview = (assetIds, directory) =>
  invoke('library_relocate_preview', { assetIds, directory });
export const libraryRelocateApply = (assetIds, directory) =>
  invoke('library_relocate_apply', { assetIds, directory });
// scope: { kind: 'auto' } | { kind: 'everywhere' } | { kind: 'directory', path }
export const libraryMissingLocate = (assetIds, scope) =>
  invoke('library_missing_locate', { assetIds, scope });
export const libraryMissingLocateCancel = () => invoke('library_missing_locate_cancel');
export const libraryMissingTwins = (assetIds) => invoke('library_missing_twins', { assetIds });
export const libraryMissingTwinsMerge = (picks) => invoke('library_missing_twins_merge', { picks });
export const libraryRelocateApplyLocated = (picks) =>
  invoke('library_relocate_apply_located', { picks });
export const libraryRemoveFromCatalog = (assetIds) =>
  invoke('library_remove_from_catalog', { assetIds });
export const similarPhotos = (assetId, k = 12, mode = 'similar') =>
  invoke('similar_photos', { assetId, k, mode });
export const libraryCaptureTimeTargets = (assetIds) =>
  invoke('library_capture_time_targets', { assetIds });
export const libraryCaptureTimeApply = (request) =>
  invoke('library_capture_time_apply', { request });
export const selectGpxFiles = () => invoke('select_gpx_files');
export const previewGpxGeotag = (request) => invoke('preview_gpx_geotag', { request });
export const gpxTrackGeometry = (paths, maxInterpolationGapSeconds) =>
  invoke('gpx_track_geometry', { paths, maxInterpolationGapSeconds });
export const applyGpxGeotag = (preview) => invoke('apply_gpx_geotag', { preview });
export const undoGpxGeotag = (batchId) => invoke('undo_gpx_geotag', { batchId });
export const libraryMapExtent = (text, facets, smartId = null) =>
  invoke('library_map_extent', { text, facets: facetScope(facets), smartId });
export const libraryMapAssets = (scopeId, bounds, zoom) =>
  invoke('library_map_assets', { scopeId, bounds, zoom });
export const libraryMapMembers = (scopeId, bounds, offset = 0, limit = 50) =>
  invoke('library_map_members', { scopeId, bounds, offset, limit });
export const libraryMapClose = (scopeId) => invoke('library_map_close', { scopeId });
export const mapPlaceSearch = (query) => invoke('map_place_search', { query });
export const libraryCollectionCreate = (name, parentId = null) =>
  invoke('library_collection_create', { name, parentId });
export const libraryCollectionRename = (collectionId, name) =>
  invoke('library_collection_rename', { collectionId, name });
export const libraryCollectionMove = (collectionId, newParentId = null) =>
  invoke('library_collection_move', { collectionId, newParentId });
export const libraryCollectionDelete = (collectionId) =>
  invoke('library_collection_delete', { collectionId });
export const libraryCollectionSetCover = (collectionId, assetId = null) =>
  invoke('library_collection_set_cover', { collectionId, assetId });
export const libraryCollectionSetStyle = (collectionId, style) =>
  invoke('library_collection_set_style', { collectionId, style });
export const libraryCollectionReorder = (collectionIds) =>
  invoke('library_collection_reorder', { collectionIds });
export const libraryCollectionAddAssets = (collectionId, assetIds) =>
  invoke('library_collection_add_assets', { collectionId, assetIds });
export const libraryCollectionToggleAssets = (collectionId, assetIds) =>
  invoke('library_collection_toggle_assets', { collectionId, assetIds });
export const libraryCollectionRemoveAssets = (collectionId, assetIds) =>
  invoke('library_collection_remove_assets', { collectionId, assetIds });
export const libraryCollectionTransferAssets = (sourceId, destinationId, assetIds, includeNested) =>
  invoke('library_collection_transfer_assets', { sourceId, destinationId, assetIds, includeNested });
export const libraryWorkspaceList = () => invoke('library_workspace_list');
export const libraryWorkspaceCreate = (name) => invoke('library_workspace_create', { name });
export const libraryWorkspaceFromSource = (sourceId) =>
  invoke('library_workspace_from_source', { sourceId });
export const libraryWorkspaceUpdate = (workspace) => invoke('library_workspace_update', { workspace });
export const libraryWorkspaceDelete = (workspaceId) => invoke('library_workspace_delete', { workspaceId });
export const libraryWorkspaceFolders = (workspaceId, dirs, add) =>
  invoke('library_workspace_folders', { workspaceId, dirs, add });
export const libraryWorkspaceCollections = (workspaceId, collectionIds, add) =>
  invoke('library_workspace_collections', { workspaceId, collectionIds, add });
export const libraryWorkspaceAutoImport = (workspaceId, dir, on) =>
  invoke('library_workspace_auto_import', { workspaceId, dir, on });
export const libraryWorkspaceExport = (workspaceId, destPath) =>
  invoke('library_workspace_export', { workspaceId, destPath });
export const libraryWorkspaceImport = (path) => invoke('library_workspace_import', { path });
export const selectCatalogFile = () => invoke('select_catalog_file');
export async function pickWorkspaceFile() {
  const picked = await window.__TAURI__?.dialog?.open?.({
    multiple: false,
    directory: false,
    filters: [{ name: 'RedLnx Workspace', extensions: ['redlnxworkspace'] }],
  });
  if (!picked) return null;
  return typeof picked === 'string' ? picked : picked.path || null;
}
export const libraryFileopsPlan = (selection, destination, destinationChosen = false) =>
  invoke('library_fileops_plan', { selection, destination, destinationChosen });
export const libraryFileopsPlanFolder = (from, to) =>
  invoke('library_fileops_plan_folder', { from, to });
export const libraryFileopsMove = (selection, destination, destinationChosen = false) =>
  invoke('library_fileops_move', { selection, destination, destinationChosen });
export const libraryFileopsMoveFolder = (from, to) =>
  invoke('library_fileops_move_folder', { from, to });
export const onLibraryFolderMoveProgress = (run) =>
  listen('library-folder-move-progress', (event) => run(event.payload));
export const libraryFileopsUndo = (opId) => invoke('library_fileops_undo', { opId });
export const libraryTrainIncludeSet = (kind, key, included) =>
  invoke('library_train_include_set', { kind, key, included });
export const libraryTrainSources = () => invoke('library_train_sources');
export const libraryPreviewsStart = (scope = null) => invoke('library_previews_start', { scope });
export const libraryPreviewsPause = () => invoke('library_previews_pause');
export const libraryPreviewsProgress = (scope = null) =>
  invoke('library_previews_progress', { scope });
export const libraryDedupGroups = () => invoke('library_dedup_groups');
export const libraryDedupMergeGroups = (keeperAssetIds) =>
  invoke('library_dedup_merge_groups', { keeperAssetIds });
export const libraryDedupPause = () => invoke('library_dedup_pause');
export const libraryDedupProgress = () => invoke('library_dedup_progress');
export const libraryNeardupScanStart = () => invoke('library_neardup_scan_start');
export const libraryNeardupScanPause = () => invoke('library_neardup_scan_pause');
export const libraryNeardupProgress = () => invoke('library_neardup_progress');
export const libraryNeardupGroups = () => invoke('library_neardup_groups');
export const libraryNeardupMerge = (keeperAssetId, duplicateAssetIds) =>
  invoke('library_neardup_merge', { keeperAssetId, duplicateAssetIds });

export function onCatalogImportProgress(run) {
  return listen('library-catalog-import-progress', (event) => run(event.payload));
}

export function onSearchStatus(run) {
  return listen('library-search-status', (event) =>
    run(event.payload?.status ?? event.payload),
  );
}

export function onIngestProgress(run) {
  return listen('library-ingest-progress', (event) => run(event.payload));
}

// An edited photo's stored previews were rewritten from its develop frame:
// swap the URLs already on screen, then let thumbnail views re-read them.
listen?.('library-preview-updated', ({ payload }) => {
  if (!payload?.assetId) return;
  reloadLibraryPreviews(payload.assetId, payload.variantId || null)
    .catch(() => {})
    .then(() => {
      window.dispatchEvent(new CustomEvent('redlnx:library-preview-updated', { detail: payload }));
    });
});

export function onPreviewsProgress(run) {
  return listen('library-previews-progress', (event) => run(event.payload));
}

export function onImportJobProgress(run) {
  return listen('library-import-job-progress', (event) => run(event.payload));
}

export function onImportScanProgress(run) {
  return listen('library-import-scan-progress', (event) => run(event.payload));
}

export function onImportDuplicateProgress(run) {
  return listen('library-import-duplicate-progress', (event) => run(event.payload));
}

export function onImportDates(run) {
  return listen('library-import-dates', (event) => run(event.payload));
}

export function onDedupProgress(run) {
  return listen('library-dedup-progress', (event) => run(event.payload));
}

export function onNeardupProgress(run) {
  return listen('library-neardup-progress', (event) => run(event.payload));
}

export function onLibraryMutation(run) {
  return listen('library-catalog-mutated', (event) => run(event.payload));
}
