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

// Backend progress events to the footer line (drawn by shared/status.js):
// level, activity, progress; last activity wins. Events whose controllers
// already write the footer (`profiling-progress`, `cuda-download-progress`,
// pack preview) are not handled here: one writer each.

import { listen } from '../core/tauri.js';
import { t } from '../i18n/index.js';
import { createSearchStatusTracker } from './search-status.js';
import { setFooterStatus, resetFooterStatus } from './status.js';

const TONE = {
  working: 'working',
  done: 'success',
  error: 'error',
  warning: 'warning',
  ready: 'ready',
};

function apply(level, activity, { progress = null, indeterminate = false, autoResetMs = 0 } = {}) {
  if (level === 'ready') {
    resetFooterStatus();
    return;
  }
  setFooterStatus(activity, TONE[level] || 'ready', { progress, indeterminate, autoResetMs });
}

// --- Public producer API (used by non-Tauri callers, e.g. manual-edit full-res) ---
export function reportWorking(activity, options = {}) {
  apply('working', activity, options);
}

export function reportDone(activity, { autoResetMs = 1800 } = {}) {
  apply('done', activity, { autoResetMs });
}

export function reportError(activity, { autoResetMs = 3600 } = {}) {
  apply('error', activity, { autoResetMs });
}

export function reportPaused(activity, { autoResetMs = 2400 } = {}) {
  apply('warning', activity, { autoResetMs });
}

export function clearStatus() {
  apply('ready', null);
}

// --- Wiring ---
function pct(done, total) {
  const d = Number(done);
  const tot = Number(total);
  if (!Number.isFinite(tot) || tot <= 0 || !Number.isFinite(d)) return null;
  return Math.max(0, Math.min(100, (d / tot) * 100));
}

// A "phase-style" library pass (previews / ingest): shared handler shaped by the
// caller's per-state labels, so the two passes reuse ONE reducer.
function handlePhasePass(payload, { runningPhases, runningLabel, buildingPhase, buildingLabel, doneLabel, failLabel }) {
  const p = payload || {};
  const phase = String(p.phase || '');
  if (phase === 'error') {
    reportError(t('statusbar.failed', { activity: failLabel }));
    return;
  }
  if (phase === 'done') {
    reportDone(doneLabel);
    return;
  }
  if (phase === 'paused') {
    reportPaused(t('statusbar.paused'));
    return;
  }
  if (buildingPhase && phase === buildingPhase) {
    reportWorking(buildingLabel, { indeterminate: true });
    return;
  }
  if (!runningPhases || runningPhases.includes(phase)) {
    reportWorking(runningLabel(p), { progress: pct(p.done, p.total) });
  }
}

let installed = false;

// Register every backend progress channel ONCE. Idempotent + Tauri-guarded so a
// browser preview (no window.__TAURI__) is a silent no-op.
export function installStatusBus() {
  if (installed || typeof listen !== 'function') return;
  installed = true;
  const searchStatus = createSearchStatusTracker();

  // Style-develop batch AND raster export share `processing-progress`; the
  // `status` field ('denoising'/'encoding') marks the export leg.
  listen('processing-progress', (event) => {
    const p = event.payload || {};
    const total = Number(p.total) || 0;
    const done = (Number(p.completed) || 0) + (Number(p.failed) || 0);
    if (p.status === 'cancelled') {
      reportPaused(t('common.cancelled'));
      return;
    }
    const isExport = p.status === 'denoising' || p.status === 'encoding';
    if (total > 0 && done >= total) {
      reportDone(isExport ? t('statusbar.exported') : t('statusbar.batchDone'));
      return;
    }
    const label = p.status === 'denoising'
      ? t('statusbar.denoising', { done, total })
      : isExport
        ? t('statusbar.exporting', { done, total })
        : t('statusbar.developing', { done, total });
    reportWorking(label, { progress: pct(done, total) });
  });

  // Cull analysis steps.
  listen('cull-progress', (event) => {
    const p = event.payload || {};
    const total = Number(p.total) || 0;
    const current = Number(p.current) || 0;
    if (total > 0 && current >= total) {
      reportDone(t('statusbar.culled'));
      return;
    }
    reportWorking(t('statusbar.culling', { current, total }), { progress: pct(current, total) });
  });

  // In-place path registration (Add photos).
  listen('library-ingress-progress', (event) => {
    const p = event.payload || {};
    const total = Number(p.total) || 0;
    const done = Number(p.done) || 0;
    if (total > 0 && done >= total) {
      reportDone(t('statusbar.registered'));
      return;
    }
    reportWorking(t('statusbar.registering', { done, total }), { progress: pct(done, total) });
  });

  listen('library-import-job-progress', (event) => {
    const p = event.payload || {};
    if (p.phase === 'attention') {
      reportPaused(t('statusbar.photoImportAttention', { count: p.failed }));
      return;
    }
    handlePhasePass(p, {
      runningPhases: ['queued', 'importing'],
      runningLabel: (progress) =>
        t('statusbar.photoImporting', { done: progress.done, total: progress.total }),
      doneLabel: t('statusbar.photoImported'),
      failLabel: t('statusbar.photoImportActivity'),
    });
  });

  // CLIP embedding pass + HNSW index build.
  listen('library-ingest-progress', (event) => {
    handlePhasePass(event.payload, {
      runningPhases: ['embedding'],
      runningLabel: (p) => t('statusbar.indexing', { done: p.done, total: p.total }),
      buildingPhase: 'hnsw',
      buildingLabel: t('statusbar.indexBuilding'),
      doneLabel: t('statusbar.indexed'),
      failLabel: t('statusbar.indexingActivity'),
    });
  });

  // One-time content-fingerprint backfill; same shape as the embedding pass
  // (`paused` phase, done/total).
  listen('library-fingerprint-progress', (event) => {
    handlePhasePass(event.payload, {
      runningPhases: ['fingerprint'],
      runningLabel: (p) => t('statusbar.fingerprinting', { done: p.done, total: p.total }),
      doneLabel: t('statusbar.fingerprinted'),
      failLabel: t('statusbar.fingerprintingActivity'),
    });
  });

  // Preview (thumbnail) generation pass.
  listen('library-previews-progress', (event) => {
    handlePhasePass(event.payload, {
      runningPhases: ['previews'],
      runningLabel: (p) => t('statusbar.previews', { done: p.done, total: p.total }),
      doneLabel: t('statusbar.previewsDone'),
      failLabel: t('statusbar.previewsActivity'),
    });
  });

  // Semantic search lifecycle.
  listen('library-search-status', (event) => {
    const state = searchStatus.update(event.payload);
    if (!document.getElementById('section-catalog')?.classList.contains('active')) return;
    if (!state.inFlight) {
      clearStatus();
      return;
    }
    const label = state.status === 'loading_model'
      ? t('catalog.searchStatusLoadingModel')
      : state.status === 'downloading_model'
        ? t('catalog.searchStatusDownloadingModel')
        : t('catalog.searchStatusSearching');
    reportWorking(label, { indeterminate: true });
  });
}
