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

import { navigateTo } from '../shell-bridge.js';
import { selectionList } from './library-selection.svelte.js';
import {
  t, showToast, previewGpxGeotag, gpxTrackGeometry, applyGpxGeotag, undoGpxGeotag,
} from '../library-bridge.js';
import { bumpLibraryData } from './library-filter.svelte.js';
import { loadRecentOps } from '../jobs-store.svelte.js';

export const gpxGeotag = $state({ open: false, photoIds: [], selectionKey: '', revision: 0, busy: false });

export function openGpxGeotag(assets) {
  if (gpxGeotag.busy) return;
  const photoIds = [...new Set(assets.map((asset) => String(asset.asset_id ?? '')).filter(Boolean))];
  if (!photoIds.length) return;
  gpxGeotag.photoIds = photoIds;
  gpxGeotag.selectionKey = JSON.stringify(selectionList());
  gpxGeotag.revision += 1;
  gpxGeotag.open = true;
  navigateTo('catalog');
}

export function closeGpxGeotag() {
  if (gpxGeotag.busy) return;
  gpxGeotag.open = false;
  gpxGeotag.photoIds = [];
  gpxGeotag.selectionKey = '';
}

const sum = (reports, key) => reports.reduce((total, report) => total + report[key], 0);

// One toast per undo, whatever it met; the photos left as they are show in
// Recent operations.
async function undoGeotag(batchIds) {
  const reports = [];
  let failure = null;
  try {
    for (const batchId of batchIds) reports.push(await undoGpxGeotag(batchId));
  } catch (error) {
    failure = error;
  }
  bumpLibraryData({ folders: false });
  void loadRecentOps(0);
  if (!reports.length) {
    showToast(String(failure), 'error');
    return;
  }
  const failed = sum(reports, 'failed');
  showToast(t('catalog.gpxUndone', { count: sum(reports, 'applied'), failed }), failed || failure ? 'warning' : 'success');
}

/// One toast for one or more geotag writes (several map pins placed
/// together), whose Undo takes them all back.
export function announceGeotag(reports) {
  const batchIds = reports.filter((report) => report.applied).map((report) => report.batchId);
  const failed = sum(reports, 'failed');
  showToast(t('catalog.gpxApplied', {
    count: sum(reports, 'applied'), skipped: sum(reports, 'skipped'), failed,
  }), failed ? 'warning' : 'success', batchIds.length ? {
    action: t('catalog.fileopsUndo'), onaction: () => undoGeotag(batchIds),
  } : {});
}

// Writes a previewed geotag (GPX or map placement); `announce: false` leaves
// the toast to a caller that writes several.
export async function applyGeotag(preview, { announce = true } = {}) {
  const report = await applyGpxGeotag(preview);
  bumpLibraryData({ folders: false });
  void loadRecentOps(0);
  if (announce) announceGeotag([report]);
  return report;
}

// The queue survives dialog close/reopen, so a pending read never overlaps another.
let previewInFlight = false;
let pendingPreview = null;

export function cancelQueuedGpxPreview() {
  pendingPreview?.resolve(null);
  pendingPreview = null;
}

export function requestGpxPreview(request) {
  cancelQueuedGpxPreview();
  return new Promise((resolve, reject) => {
    pendingPreview = { request, resolve, reject };
    void drainPreview();
  });
}

async function drainPreview() {
  if (previewInFlight) return;
  previewInFlight = true;
  while (pendingPreview) {
    const job = pendingPreview;
    pendingPreview = null;
    try {
      job.resolve(await previewGpxGeotag(job.request));
    } catch (failure) {
      job.reject(failure);
    }
  }
  previewInFlight = false;
}

let geometryInFlight = false;
let pendingGeometry = null;

export function cancelQueuedGpxGeometry() {
  pendingGeometry?.resolve(null);
  pendingGeometry = null;
}

export function requestGpxGeometry(paths, maxInterpolationGapSeconds) {
  cancelQueuedGpxGeometry();
  return new Promise((resolve, reject) => {
    pendingGeometry = { paths, maxInterpolationGapSeconds, resolve, reject };
    void drainGeometry();
  });
}

async function drainGeometry() {
  if (geometryInFlight) return;
  geometryInFlight = true;
  while (pendingGeometry) {
    const job = pendingGeometry;
    pendingGeometry = null;
    try { job.resolve(await gpxTrackGeometry(job.paths, job.maxInterpolationGapSeconds)); }
    catch (failure) { job.reject(failure); }
  }
  geometryInFlight = false;
}
