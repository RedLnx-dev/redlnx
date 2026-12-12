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

import { invoke, listen } from '../../core/tauri.js';
import { flushDevelopAutosave } from '../../features/manual-edit/autosave.js';
import { t } from './i18n.js';
import { showToast } from '../../shared/toast.js';
import { buildBatchExportPayload } from './export-payload.js';
export {
  exportCurrentJpg,
  readPhotoSettings,
} from '../../features/manual-edit/api.js';

export { t } from './i18n.js';
export { lastDir, rememberDir } from '../../core/last-dir.js';
export { showToast } from '../../shared/toast.js';

export const pickExportDir = (startDir = null) => invoke('select_folder', { startDir });
export const pickSaveFile = (startDir, fileName, extension) =>
  invoke('select_save_file', { startDir, fileName, extension });

export async function exportBatch({
  photos,
  outputDirectory,
  format,
  quality,
  maxFileSizeKb,
  denoise,
  maxDimension,
  resolutionDpi,
  outputProfile,
  embedMetadata,
  lrSeamV1,
  outputNames,
  watermarkName,
  plugins,
  existingFiles,
  collisionSuffix,
  onprogress,
}) {
  return exportWithProgress(
    'export_processed_photos',
    buildBatchExportPayload({
      photos,
      outputDirectory,
      format,
      quality,
      maxFileSizeKb,
      denoise,
      maxDimension,
      resolutionDpi,
      outputProfile,
      embedMetadata,
      lrSeamV1,
      outputNames,
      watermarkName,
      plugins,
      existingFiles,
      collisionSuffix,
    }),
    'raster-export-progress',
    onprogress,
  );
}

export function exportMultiTarget({
  photos,
  variantIds = null,
  outputDirectory,
  targets,
  lrSeamV1,
  watermarkName,
  denoise = false,
  existingFiles = 'unique',
  collisionSuffix = null,
  onprogress,
}) {
  return exportWithProgress('export_multi_target', {
    photos,
    outputDirectory,
    targets,
    lrSeamV1: lrSeamV1 === true,
    watermarkName: watermarkName || null,
    // One per photo, null for the photo itself: a virtual copy exports its own develop.
    variantIds: Array.isArray(variantIds) && variantIds.some(Boolean) ? variantIds : null,
    denoise,
    existingFiles: existingFiles || 'unique',
    collisionSuffix: existingFiles === 'suffix' && collisionSuffix ? collisionSuffix : null,
  }, 'multi-export-progress', onprogress);
}

async function exportWithProgress(command, args, eventName, onprogress) {
  // Exports read the sidecars: the open photo's last edit is written first.
  await flushDevelopAutosave();
  // Subscribe before starting so even the first completion is observable.
  const stop = onprogress ? await listen(eventName, (event) => onprogress(event.payload || {})) : null;
  try {
    return await invoke(command, args);
  } finally {
    stop?.();
  }
}

/// Photos the GPU memory share could not hold whole ran in bands or on the CPU.
export async function warnDeviceNotices() {
  const notices = await invoke('export_device_notices').catch(() => []);
  if (notices.length) showToast(t('workbench.exportDeviceNotice'), 'warning');
}

export const startHotFolder = ({ inputDir, request, styleId, styleStrength }) =>
  invoke('hot_folder_start', { inputDir, request, styleId, styleStrength });

export const pauseMultiExport = (paused) => invoke('multi_export_pause', { paused });
export const cancelMultiExport = () => invoke('multi_export_cancel');

export function revealPath(path) {
  const opener = window.__TAURI__?.opener;
  return opener?.openPath ? opener.openPath(path) : Promise.resolve();
}

export const cancelExport = () => invoke('cancel_raster_export');

export function onPluginProgress(run) {
  return listen('plugin-job-progress', (event) => run(event.payload || {}));
}
