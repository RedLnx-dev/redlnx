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

import { folderAccessMessage } from '../folder-access.js';
import {
  importRenameFolder,
  libraryFileopsMove,
  libraryFileopsMoveFolder,
  libraryFileopsPlan,
  libraryFileopsPlanFolder,
  libraryFileopsUndo,
  onLibraryFolderMoveProgress,
  selectFolder,
  showToast,
  t,
} from '../library-bridge.js';
import { folderBrowse } from './library-browse.svelte.js';
import {
  isFolderDescendant,
  moveFolderSubtree,
  projectMovedFolderPath,
} from './folder-tree.js';
import {
  libraryBrowser,
  replaceBrowserFolderPath,
} from './library-browser.svelte.js';
import { clearSelection } from './library-selection.svelte.js';
import { clearFolderSelection } from './folder-selection.svelte.js';

export const folderMove = $state({
  intent: null,
  plan: null,
  planning: false,
  moving: false,
  route: '',
  error: '',
  busyPaths: [],
  moveIndex: 0,
  progressBase: 0,
  progress: null,
});

const SEPARATORS = /[\\/]/;

function separatorOf(path) {
  return path.includes('\\') ? '\\' : '/';
}

function baseNameOf(path) {
  return path.split(SEPARATORS).filter(Boolean).at(-1) ?? path;
}

function parentOf(path) {
  const cut = path.lastIndexOf(separatorOf(path));
  return cut > 0 ? path.slice(0, cut) : '';
}

function joinPath(dir, name) {
  const sep = separatorOf(dir);
  return dir.endsWith(sep) ? dir + name : dir + sep + name;
}

function targetIdentity(path) {
  const normalized = path.replaceAll('\\', '/');
  return /^[a-z]:/i.test(normalized) ? normalized.toLocaleLowerCase() : normalized;
}

export function isFolderBusy(path) {
  return folderMove.busyPaths.some(
    (busy) =>
      path === busy || isFolderDescendant(path, busy) || isFolderDescendant(busy, path),
  );
}

export function canDropFolder(from, to) {
  return (
    to !== from &&
    to !== parentOf(from) &&
    !isFolderDescendant(to, from) &&
    !isFolderBusy(to)
  );
}

export async function requestFolderMove(input, to) {
  const nodes = (Array.isArray(input) ? input : [input]).filter((node) => node?.path);
  if (!nodes.length) return;
  if (folderMove.moving) { showToast(t('catalog.fileopsBusy'), 'info'); return; }
  if (nodes.some((node) => isFolderBusy(node.path))) {
    showToast(t('catalog.fileopsBusy'), 'info');
    return;
  }
  const moves = nodes.map((node) => ({
    node,
    from: node.path,
    destination: joinPath(to, baseNameOf(node.path)),
  }));
  const targetKeys = moves.map((move) => targetIdentity(move.destination));
  folderMove.intent = {
    kind: 'folder',
    nodes,
    moves,
    from: moves[0].from,
    to,
    destination: moves.length === 1 ? moves[0].destination : to,
  };
  folderMove.plan = null;
  folderMove.route = '';
  folderMove.error = '';
  folderMove.planning = true;
  if (new Set(targetKeys).size !== targetKeys.length) {
    folderMove.error = t('catalog.moveFoldersDuplicateTargets');
    folderMove.planning = false;
    return;
  }
  try {
    const plans = await Promise.all(
      moves.map((move) => libraryFileopsPlanFolder(move.from, move.destination)),
    );
    folderMove.intent = {
      ...folderMove.intent,
      moves: moves.map((move, index) => ({ ...move, plan: plans[index] })),
    };
    folderMove.plan = {
      folderPlans: plans,
      transferBytes: plans.reduce(
        (total, plan) => total + plan.bytes,
        0,
      ),
      totals: {
        photos: plans.reduce((total, plan) => total + plan.photos, 0),
        files: plans.reduce((total, plan) => total + plan.files, 0),
        bytesToMove: plans.reduce((total, plan) => total + plan.bytes, 0),
      },
    };
    folderMove.route = 'folders';
  } catch (failure) {
    folderMove.error = folderAccessMessage(failure);
  } finally {
    folderMove.planning = false;
  }
}

export async function requestPhotoMove(assetIds, destination, source) {
  const ids = [...new Set((assetIds || []).map(String).filter(Boolean))];
  if (!ids.length || !destination) return;
  if (folderMove.moving) { showToast(t('catalog.fileopsBusy'), 'info'); return; }
  if (isFolderBusy(destination)) {
    showToast(t('catalog.fileopsBusy'), 'info');
    return;
  }
  folderMove.intent = { kind: 'photos', assetIds: ids, destination, source };
  folderMove.plan = null;
  folderMove.route = '';
  folderMove.error = '';
  folderMove.planning = true;
  try {
    const plan = await libraryFileopsPlan({ assetIds: ids }, destination, true);
    folderMove.plan = plan;
    folderMove.route = plan.photos.length ? 'assets' : 'gate-empty';
  } catch (failure) {
    folderMove.error = folderAccessMessage(failure);
  } finally {
    folderMove.planning = false;
  }
}

export async function chooseMoveDestination() {
  if (folderMove.moving) return;
  const intent = folderMove.intent;
  const destination = await selectFolder(intent?.destination || null);
  if (!destination || !intent) return;
  if (intent.kind === 'folder') await requestFolderMove(intent.nodes, destination);
  else await requestPhotoMove(intent.assetIds, destination, intent.source);
}

export async function renameFolder(path, name) {
  const target = String(name).trim();
  if (!target || target === baseNameOf(path)) return false;
  if (isFolderBusy(path)) {
    showToast(t('catalog.fileopsBusy'), 'info');
    return false;
  }
  folderMove.busyPaths = [path];
  try {
    await importRenameFolder(path, target);
    showToast(t('catalog.folderRenameDone', { name: target }), 'success');
    return true;
  } finally {
    folderMove.busyPaths = [];
  }
}

export function cancelFolderMove() {
  if (folderMove.moving) return;
  folderMove.intent = null;
  folderMove.plan = null;
  folderMove.route = '';
  folderMove.error = '';
  folderMove.progress = null;
}

export async function confirmFolderMove() {
  const { intent, route } = folderMove;
  if (!intent || !['folders', 'assets'].includes(route) || folderMove.moving) return;
  folderMove.moving = true;
  folderMove.error = '';
  folderMove.busyPaths =
    intent.kind === 'folder'
      ? intent.moves.flatMap((move) => [move.from, move.destination])
      : [...new Set([intent.destination, ...folderMove.plan.photos.map((photo) => parentOf(photo.source))])];
  folderMove.moveIndex = 0;
  folderMove.progressBase = 0;
  folderMove.progress = {
    bytesTransferred: 0,
    totalBytes: folderMove.plan?.transferBytes ?? folderMove.plan?.totals.bytesToMove ?? 0,
    phase: 'copying',
    bytesPerSecond: 0,
    filesTransferred: 0,
    totalFiles: folderMove.plan?.totals.files ?? 0,
  };
  let completed = false;
  let completedMoves = 0;
  try {
    if (intent.kind === 'photos') {
      const report = await libraryFileopsMove(
        { assetIds: intent.assetIds },
        intent.destination,
        true,
      );
      if (report.photosMoved) clearSelection();
      reportToast(report);
    } else {
      let projected = folderBrowse.data;
      let location = libraryBrowser.folderPath;
      for (const [index, move] of intent.moves.entries()) {
        folderMove.moveIndex = index;
        const report = await libraryFileopsMoveFolder(move.from, move.destination);
        projected = moveFolderSubtree(projected, move.from, move.destination) || projected;
        location = projectMovedFolderPath(location, move.from, move.destination);
        folderBrowse.data = projected;
        replaceBrowserFolderPath(location);
        completedMoves += 1;
        folderMove.progressBase += move.plan.bytes;
        reportToast(report);
      }
      clearFolderSelection();
    }
    completed = true;
  } catch (failure) {
    const message = folderAccessMessage(failure);
    folderMove.error = completedMoves
      ? t('catalog.moveFoldersPartialFailure', { count: completedMoves, error: message })
      : message;
    if (completedMoves) clearFolderSelection();
  } finally {
    folderMove.busyPaths = [];
    folderMove.moving = false;
    if (completed) cancelFolderMove();
  }
}

void onLibraryFolderMoveProgress((progress) => {
  if (!folderMove.moving || !progress) return;
  const intent = folderMove.intent;
  const move = intent?.kind === 'folder' ? intent.moves[folderMove.moveIndex] : intent;
  if (progress.destination !== move?.destination) return;
  if (intent.kind === 'folder' && progress.source !== move.from) return;
  // Removing the originals counts this folder's files again from zero.
  const recounted = progress.phase === 'cleanup' || progress.phase === 'trash';
  folderMove.progress = recounted
    ? progress
    : {
        ...progress,
        bytesTransferred: folderMove.progressBase + progress.bytesTransferred,
        totalBytes: folderMove.plan?.transferBytes ?? progress.totalBytes,
      };
});

/** What a running move shows, wherever it is shown (`TransferReadout` props). */
export function folderMoveReadout() {
  const progress = folderMove.progress;
  return {
    phase: t(`catalog.transferPhase_${progress?.phase || 'copying'}`),
    count: progress?.totalFiles
      ? t('catalog.transferFiles', { done: progress.filesTransferred ?? 0, total: progress.totalFiles })
      : '',
    bytesDone: progress?.bytesTransferred ?? 0,
    totalBytes: progress?.totalBytes ?? 0,
    bytesPerSecond: progress?.bytesPerSecond ?? 0,
  };
}

export function folderBusyReason(path) {
  if (!isFolderBusy(path)) return '';
  return t('catalog.moveFolderInProgress', { destination: folderMove.intent?.destination || path });
}

function reportToast(report) {
  const parts = [t('catalog.moveFolderDone', { count: report.photosMoved })];
  if (report.photosCrossed) {
    parts.push(
      t('catalog.moveFolderCrossed', {
        count: report.photosCrossed,
        trashed: report.discarded?.files ?? 0,
      }),
    );
  }
  if (report.discarded?.stopped) {
    parts.push(t('catalog.moveFolderDiscardStopped', { reason: report.discarded.stopped }));
  }
  if (report.photosFailed) {
    parts.push(t('catalog.moveFolderFailed', { count: report.photosFailed }));
  }
  if (report.refused?.length) {
    parts.push(t('catalog.moveFolderRefusedCount', { count: report.refused.length }));
  }
  const troubled = report.photosFailed || report.refused?.length || report.discarded?.stopped;
  showToast(parts.join(' '), troubled ? 'warning' : 'success', {
    action: t('catalog.fileopsUndo'),
    onaction: () => undoFileOp(report.opId),
  });
}

async function undoFileOp(opId) {
  try {
    const report = await libraryFileopsUndo(opId);
    const message = t('catalog.fileopsUndone', { count: report.photosMoved });
    showToast(
      report.photosFailed
        ? `${message} ${t('catalog.moveFolderFailed', { count: report.photosFailed })} ${t('catalog.fileopsFailureDetails')}`
        : message,
      report.photosFailed ? 'warning' : 'success',
    );
  } catch (failure) {
    showToast(folderAccessMessage(failure), 'error');
  }
}
