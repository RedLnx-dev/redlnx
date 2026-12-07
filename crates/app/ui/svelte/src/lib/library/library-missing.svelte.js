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

import {
  libraryMissingGroups,
  libraryMissingScanCancel,
  libraryMissingScanProgress,
  libraryMissingScanStart,
  listen,
} from '../library-bridge.js';

// Closing the banner holds across launches for the count it showed: it comes
// back only when more photos go missing or the user runs a check.
const DISMISSED_KEY = 'redlnx.library.missingDismissed';

export const missingScan = $state({
  running: false,
  phase: '',
  checked: 0,
  total: 0,
  missing: 0,
  offline: 0,
  unreachable: 0,
  error: '',
  dismissedCount: Number(localStorage.getItem(DISMISSED_KEY)) || 0,
  lastChecked: null,
});

function storeDismissed(count) {
  missingScan.dismissedCount = count;
  if (count) localStorage.setItem(DISMISSED_KEY, String(count));
  else localStorage.removeItem(DISMISSED_KEY);
}

function absorb(progress) {
  if (!progress) return;
  missingScan.phase = progress.phase ?? '';
  missingScan.checked = progress.checked ?? 0;
  missingScan.total = progress.total ?? 0;
  missingScan.missing = progress.missing ?? 0;
  missingScan.offline = progress.offline ?? 0;
  missingScan.unreachable = progress.unreachable ?? 0;
  missingScan.running = progress.phase === 'running';
  if (progress.phase === 'done' || progress.phase === 'cancelled') {
    missingScan.lastChecked = new Date().toISOString();
  }
}

export async function startMissingScan() {
  missingScan.error = '';
  storeDismissed(0);
  missingScan.running = true;
  missingScan.phase = 'running';
  missingScan.checked = 0;
  missingScan.missing = 0;
  try {
    await libraryMissingScanStart();
  } catch (failure) {
    missingScan.running = false;
    missingScan.phase = 'error';
    missingScan.error = String(failure);
  }
}

export async function cancelMissingScan() {
  try {
    await libraryMissingScanCancel();
  } catch (failure) {
    missingScan.error = String(failure);
  }
}

// The grouped review: one row per broken FOLDER, built by the scan backend.
// It is not derived from the asset list on purpose — deriving it would mean
// holding every broken asset in the UI, which is the gallery of empty cards
// this flow exists to replace.
export const missingGroups = $state({
  loading: false,
  error: '',
  groups: [],
});

export async function loadMissingGroups() {
  missingGroups.loading = true;
  missingGroups.error = '';
  try {
    missingGroups.groups = (await libraryMissingGroups()) || [];
    // A relink or removal shrinks the list after the scan: keep the banner's
    // count on what is still missing.
    if (!missingScan.running) {
      missingScan.missing = missingGroups.groups.reduce(
        (total, group) => (group.state === 'missing' ? total + group.count : total),
        0,
      );
      if (missingScan.missing < missingScan.dismissedCount) storeDismissed(missingScan.missing);
    }
  } catch (failure) {
    missingGroups.groups = [];
    missingGroups.error = String(failure);
  } finally {
    missingGroups.loading = false;
  }
}

// The review panel outlives the view: showing a folder's photos switches the
// library to the folder browser, a different photo browser, and the panel has
// to still be there with the folder marked.
export const missingPanel = $state({ open: false, directory: '' });

export function openMissingPanel() {
  missingPanel.open = true;
}

export function closeMissingPanel() {
  missingPanel.open = false;
  missingPanel.directory = '';
}

export function markMissingDirectory(directory) {
  missingPanel.directory = directory;
}

export function dismissMissingBanner() {
  storeDismissed(missingScan.missing);
}

export function hasMissing() {
  return missingScan.missing > missingScan.dismissedCount;
}

let subscribed = false;

export function subscribeMissingScan() {
  if (subscribed) return () => {};
  subscribed = true;
  libraryMissingScanProgress()
    .then((status) => {
      missingScan.running = Boolean(status?.running);
      missingScan.lastChecked = status?.lastChecked ?? null;
      absorb(status?.progress);
      // The last check's answer is kept: the banner speaks for it from start.
      if (!missingScan.running) void loadMissingGroups();
    })
    .catch(() => {});
  const pending = typeof listen === 'function'
    ? listen('library-missing-scan-progress', (event) => absorb(event?.payload))
    : Promise.resolve(null);
  let disposed = false;
  let off = null;
  void pending.then((unlisten) => {
    if (disposed) unlisten?.();
    else off = unlisten;
  });
  return () => {
    disposed = true;
    subscribed = false;
    off?.();
  };
}
