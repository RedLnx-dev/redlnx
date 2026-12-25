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

import { basename } from '../../shared/path.js';
import { manualEdit } from './store-bridge.js';
import { buildExportNames, extensionForFormat } from './export-filename.js';
import { outputProfileForFormat } from './export-options.js';
import {
  exportBatch,
  exportCurrentJpg,
  lastDir,
  pickExportDir,
  pickSaveFile,
  readPhotoSettings,
  rememberDir,
  showToast,
  t,
  warnDeviceNotices,
} from './export-bridge.js';

const OLDER_RENDER_NAMES = 5;

// The photos of a batch exported from a develop saved under another render,
// named in a timed warning toast.
export function warnOlderRender(report) {
  const names = [...new Set(report?.older_render || [])].map((path) => basename(path));
  if (!names.length) return;
  const rest = names.length - OLDER_RENDER_NAMES;
  const listed = names.slice(0, OLDER_RENDER_NAMES).join(', ') + (rest > 0 ? t('common.moreCount', { count: rest }) : '');
  showToast(`${t('post.exportRecapOlderRender', { count: names.length })} ${listed}`, 'warning');
}

async function pickManualPath(proposedName, format) {
  const extension = extensionForFormat(format);
  const picked = await pickSaveFile(
    lastDir('export.single'),
    `${proposedName}.${extension}`,
    extension,
  );
  if (!picked?.path) return null;
  rememberDir('export.single', picked.dir);
  return picked.path;
}

function liveSessionFor(path) {
  const state = manualEdit.getState();
  if (!state.adjustments || !path) return null;
  const current = String(state.photoPath || '').toLowerCase();
  return current === String(path).toLowerCase() ? state : null;
}

/// `photos` carries the rows the name template reads (path + capture_ts);
/// `paths` stays the plain string list every backend command already takes.
export async function executeExport({
  paths,
  variantId = null,
  photos,
  options,
  onstart,
  nameTemplate,
  presetName,
  watermarkName = '',
  existingFiles = 'unique',
  collisionSuffix = null,
  destination: selectedDestination = null,
  onprogress,
}) {
  const count = paths.length;
  // A copy is live only when it is the copy open in the session.
  const session = liveSessionFor(paths[0]);
  const live = variantId ? (session?.activeVariantId === variantId ? session : null) : session;
  const rows = Array.isArray(photos) && photos.length === count ? photos : paths;
  const names = buildExportNames(nameTemplate, rows, {
    extension: extensionForFormat(options.format),
    preset: presetName,
  });
  let destination;
  try {
    destination = selectedDestination || (count === 1
      ? await pickManualPath(names[0].replace(/\.[^.]+$/, ''), options.format)
      : await pickExportDir(lastDir('export.single')));
  } catch (error) {
    showToast(String(error), 'error');
    return null;
  }
  if (!destination) return null;
  if (count > 1) rememberDir('export.single', destination);

  onstart?.();
  onprogress?.({ total: count, completed: 0, failed: 0, current_file: paths[0], status: 'encoding' });
  showToast(t('manualEdit.toolbar.exporting'), 'info');
  try {
    if (count === 1) {
      const single = live || { adjustments: await readPhotoSettings(paths[0], variantId) };
      const encoding = {
        ...options,
        outputProfile: outputProfileForFormat(options.format, options.outputProfile),
        watermarkName: watermarkName || null,
      };
      if (!live) encoding.photoPath = paths[0];
      const written = await exportCurrentJpg(
        destination,
        single.adjustments,
        single.lrSeamV1 === true,
        encoding,
      );
      showToast(t('manualEdit.toast.exported', { path: written }), 'success');
      await warnDeviceNotices();
      onprogress?.({ total: 1, completed: 1, failed: 0, current_file: paths[0], status: 'completed' });
      return { successful: 1, failed: 0, destination: written };
    }

    const report = await exportBatch({
      photos: paths,
      outputDirectory: destination,
      ...options,
      denoise: false,
      lrSeamV1: false,
      outputNames: names,
      watermarkName,
      existingFiles,
      collisionSuffix,
      onprogress,
    });
    const result = {
      successful: Number(report?.successful || 0),
      skipped: Number(report?.skipped || 0),
      failed: Number(report?.failed || 0),
      destination: report?.output_directory || destination,
      failures: report?.failures || [],
    };
    showToast(
      t('post.exportDialogDone', {
        count: result.successful,
        failed: result.failed,
      }) + (result.skipped ? t('post.exportRecapSkipped', { count: result.skipped }) : ''),
      result.failed ? 'error' : 'success',
    );
    warnOlderRender(report);
    await warnDeviceNotices();
    return result;
  } catch (error) {
    if (String(error).includes('export cancelled')) {
      showToast(t('workbench.exportCancelled'), 'info');
      return { cancelled: true };
    }
    showToast(String(error), 'error');
    return { error: String(error) };
  }
}
