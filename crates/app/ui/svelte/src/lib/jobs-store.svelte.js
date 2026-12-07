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

import { listen } from '../../core/tauri.js';
import { describeRollback } from './library/undo-report.js';
import {
  catalogImportProgress,
  denoisePrecomputeCancel,
  denoisePrecomputeProgress,
  exportRunPause,
  exportRunResume,
  exportRunStatus,
  exportRunStop,
  facesEmbedPause,
  facesEmbedProgress,
  facesEmbedStart,
  fingerprintPause,
  hotFolderPause,
  hotFolderResume,
  hotFolderStatus,
  hotFolderStop,
  fingerprintProgress,
  fingerprintStart,
  geotagProgress,
  governorStatus,
  photoMergeProgress,
  photoMergeCancel,
  importPause,
  importProgress,
  importResume,
  jobPolicyList,
  ingestPause,
  missingScanCancel,
  missingScanProgress,
  missingScanStart,
  operationAction,
  recentOperations,
  ingestProgress,
  ingestStart,
  previewsPause,
  previewsProgress,
  previewsRetryFailed,
  previewsStart,
  semanticPause,
  semanticProgress,
} from './jobs-bridge.js';

export const JOB_DEFS = [
  {
    key: 'photo-merge',
    transient: true,
    labelKey: 'catalog.photoMerge',
    fetch: photoMergeProgress,
    start: null,
    pause: null,
    cancel: photoMergeCancel,
    runningFlag: (status) => status?.photoMergeRunning,
  },
  {
    key: 'geotag',
    transient: true,
    labelKey: 'jobs.jobGeotag',
    fetch: geotagProgress,
    start: null,
    pause: null,
    runningFlag: (status) => status?.geotagRunning,
  },
  {
    key: 'catalog-import',
    phaseKey: 'import',
    phaseLabelKey: 'jobs.phaseImport',
    transient: true,
    labelKey: 'jobs.jobCatalogImport',
    fetch: catalogImportProgress,
    start: null,
    pause: null,
    runningFlag: (status) => status?.catalogImportRunning,
  },
  {
    key: 'import',
    phaseLabelKey: 'jobs.phaseImport',
    labelKey: 'jobs.jobImport',
    descriptionKey: 'jobs.jobImportDetail',
    fetch: importProgress,
    start: importResume,
    pause: importPause,
    runningFlag: (status) => status?.importRunning,
  },
  {
    key: 'fingerprint',
    labelKey: 'jobs.jobFingerprint',
    descriptionKey: 'jobs.jobFingerprintDetail',
    fetch: fingerprintProgress,
    start: fingerprintStart,
    pause: fingerprintPause,
    runningFlag: (status) => status?.fingerprintRunning,
  },
  {
    key: 'previews',
    labelKey: 'jobs.jobPreviews',
    descriptionKey: 'jobs.jobPreviewsDetail',
    fetch: previewsProgress,
    start: previewsStart,
    pause: previewsPause,
    retryFailed: previewsRetryFailed,
    runningFlag: (status) => status?.previewsRunning,
  },
  {
    key: 'embedding',
    labelKey: 'jobs.jobEmbedding',
    descriptionKey: 'jobs.jobEmbeddingDetail',
    fetch: ingestProgress,
    start: ingestStart,
    pause: ingestPause,
    runningFlag: (status) => status?.embeddingRunning,
  },
  {
    key: 'missing-scan',
    transient: true,
    labelKey: 'jobs.jobMissingScan',
    descriptionKey: 'jobs.jobMissingScanDetail',
    fetch: missingScanProgress,
    start: missingScanStart,
    pause: missingScanCancel,
    runningFlag: (status) => status?.missingScanRunning,
  },
  {
    key: 'denoise-precompute',
    transient: true,
    labelKey: 'jobs.jobDenoisePrecompute',
    descriptionKey: 'jobs.jobDenoisePrecomputeDetail',
    fetch: denoisePrecomputeProgress,
    start: null,
    pause: null,
    cancel: denoisePrecomputeCancel,
    runningFlag: (status) => status?.denoisePrecomputeRunning,
  },
  {
    key: 'semantic',
    labelKey: 'jobs.jobSemantic',
    descriptionKey: 'jobs.jobSemanticDetail',
    fetch: semanticProgress,
    pause: semanticPause,
    runningFlag: (status) => status?.semanticRunning,
  },
  {
    key: 'faces-embed',
    labelKey: 'jobs.jobFacesEmbed',
    fetch: facesEmbedProgress,
    start: facesEmbedStart,
    pause: facesEmbedPause,
    runningFlag: (status) => status?.facesEmbedRunning,
  },
  {
    key: 'export',
    labelKey: 'jobs.jobExport',
    fetch: exportRunStatus,
    start: exportRunResume,
    pause: exportRunPause,
    cancel: exportRunStop,
    runningFlag: (status) => status?.exportRunning,
  },
  {
    key: 'hot-folder',
    labelKey: 'jobs.jobHotFolder',
    fetch: hotFolderStatus,
    start: hotFolderResume,
    pause: hotFolderPause,
    cancel: hotFolderStop,
    runningFlag: (status) => status?.hotFolderRunning,
  },
];

const LAST_BATCH_KEY = 'redlnx.jobs.last-batch';

function savedLastBatch() {
  try {
    return JSON.parse(localStorage.getItem(LAST_BATCH_KEY) || 'null');
  } catch (_) {
    return null;
  }
}

export const jobsStore = $state({
  governor: null,
  policies: [],
  rows: [],
  training: null,
  processing: null,
  engineCompile: null,
  // A model or runtime download: { labelKey, progress }.
  download: null,
  denoiseCurrentPath: null,
  lastBatch: savedLastBatch(),
  initialized: false,
  // A full refresh has landed once: idle stages are known, and later light
  // polls keep their rows.
  detailReady: false,
  refreshError: '',
  actionError: '',
});

let refreshInFlight = null;
// Only System status reads every row; otherwise a poll reads running and
// transient rows, so it does not count the catalog for idle stages.
let detailed = false;

/// Concurrent callers share the in-flight refresh; the next call after it
/// settles starts a fresh one.
export function refreshJobs() {
  if (refreshInFlight) return refreshInFlight;
  refreshInFlight = runRefresh().finally(() => {
    refreshInFlight = null;
  });
  return refreshInFlight;
}

/// System status opened or closed. On open, a full refresh follows the poll
/// in flight, which may be a light one.
export function setJobsDetail(open) {
  detailed = open;
  if (open) void (refreshInFlight ? refreshInFlight.then(refreshJobs) : refreshJobs());
}

async function runRefresh() {
  const full = detailed;
  try {
    let partialError = '';
    const [status, policies] = await Promise.all([
      governorStatus(),
      full
        ? jobPolicyList().catch((error) => {
          partialError = String(error);
          return jobsStore.policies;
        })
        : jobsStore.policies,
    ]);
    const rows = await Promise.all(
      JOB_DEFS.map(async (def) => {
        const running = Boolean(def.runningFlag(status));
        const previous = jobsStore.rows.find((row) => row.def.key === def.key);
        if (!full && !running && !def.transient) {
          return { ...(previous ?? { def, progress: null, retry: null, last: null, indexState: null, jobError: null, fetchError: false }), running };
        }
        let progress = null;
        let retry = null;
        let last = null;
        let indexState = null;
        let jobError = null;
        let fetchError = false;
        try {
          const payload = await def.fetch();
          progress = payload?.progress ?? payload ?? null;
          retry = payload?.retry ?? null;
          last = payload?.last ?? null;
          indexState = payload?.index_state ?? null;
          jobError = payload?.error ?? null;
        } catch (error) {
          partialError ||= String(error);
          fetchError = true;
          progress = previous?.progress ?? null;
          retry = previous?.retry ?? null;
          last = previous?.last ?? null;
          indexState = previous?.indexState ?? null;
          jobError = previous?.jobError ?? null;
        }
        return { def, progress, retry, last, indexState, jobError, fetchError, running };
      }),
    );
    jobsStore.governor = status;
    jobsStore.policies = policies;
    jobsStore.rows = rows;
    jobsStore.initialized = true;
    if (full) jobsStore.detailReady = true;
    jobsStore.refreshError = partialError;
  } catch (error) {
    jobsStore.initialized = true;
    if (full) jobsStore.detailReady = true;
    jobsStore.governor = null;
    jobsStore.refreshError = String(error);
  }
}

// Recent destructive operations as the backend journals answered. `lastBatch`
// may label a listed row, never add one: a batch missing from the journal
// cannot be undone.
export const recentOps = $state({
  loading: false,
  error: '',
  lastUndo: null,
  items: [],
  total: 0,
  limit: 4,
  offset: 0,
  acting: false,
});

function labelled(items, total, offset) {
  const remembered = jobsStore.lastBatch;
  if (remembered?.batchId) {
    const row = items.find((item) => item.id === `batch:${remembered.batchId}`);
    if (!row && offset === 0 && items.length >= total) clearLastBatch(remembered.batchId);
    else if (row && remembered.packName) row.target = remembered.packName;
  }
  return items;
}

function absorbOperations(page, offset) {
  recentOps.total = Number(page?.total) || 0;
  recentOps.offset = offset;
  recentOps.items = labelled(page?.operations || [], recentOps.total, offset);
}

let recentRequest = 0;

export async function loadRecentOps(offset = recentOps.offset) {
  const request = ++recentRequest;
  recentOps.loading = true;
  recentOps.error = '';
  try {
    let page = await recentOperations(offset, recentOps.limit);
    if (request !== recentRequest) return;
    const lastOffset = Math.max(0, Math.ceil(Number(page?.total || 0) / recentOps.limit) - 1) * recentOps.limit;
    if (offset > lastOffset) {
      offset = lastOffset;
      page = await recentOperations(offset, recentOps.limit);
    }
    if (request === recentRequest) absorbOperations(page, offset);
  } catch (failure) {
    if (request === recentRequest) recentOps.error = String(failure);
  } finally {
    if (request === recentRequest) recentOps.loading = false;
  }
}

export async function runOperationAction(operation) {
  if (recentOps.acting) return false;
  recentOps.acting = true;
  recentOps.error = '';
  recentOps.lastUndo = null;
  try {
    const result = await operationAction(operation.id, operation.capability, operation.target);
    if (result?.rollbackReport) {
      recentOps.lastUndo = { id: operation.id, ...describeRollback(result.rollbackReport) };
    }
    await loadRecentOps();
    return true;
  } catch (failure) {
    // Re-read FIRST: a refusal means the list was stale, and the reason has to
    // survive the refresh that proves it.
    await loadRecentOps();
    recentOps.error = String(failure);
    return false;
  } finally {
    recentOps.acting = false;
  }
}

// Every door that moves, trashes or repoints files emits this, so the list
// stays true while the panel is open without polling it.
export function subscribeRecentOps() {
  if (typeof listen !== 'function') return () => {};
  let off = null;
  let disposed = false;
  void listen('library-catalog-mutated', () => void loadRecentOps()).then((unlisten) => {
    if (disposed) unlisten?.();
    else off = unlisten;
  });
  return () => {
    disposed = true;
    off?.();
  };
}

export function rememberLastBatch(batch) {
  jobsStore.lastBatch = batch;
  localStorage.setItem(LAST_BATCH_KEY, JSON.stringify(batch));
}

export function clearLastBatch(batchId = null) {
  if (batchId && jobsStore.lastBatch?.batchId !== batchId) return;
  jobsStore.lastBatch = null;
  localStorage.removeItem(LAST_BATCH_KEY);
}

let polling = false;

const DOWNLOAD_EVENT = 'redlnx:download';
const SEARCH_MODEL_LABEL = 'catalog.searchStatusDownloadingModel';

/// A download's start (`labelKey`) or end (null). Its progress event carries
/// no end, so the caller says when it settled; a window event, since the
/// Settings island holds its own copy of this module.
export function announceDownload(labelKey) {
  window.dispatchEvent(new CustomEvent(DOWNLOAD_EVENT, { detail: labelKey }));
}

export function startJobsPolling(intervalMs = 3000) {
  if (polling) return () => {};
  polling = true;
  void refreshJobs();
  const timer = setInterval(refreshJobs, intervalMs);

  const available = (event) => rememberLastBatch(event.detail);
  const cleared = (event) => clearLastBatch(event.detail?.batchId);
  const download = (event) => {
    jobsStore.download = event.detail ? { labelKey: event.detail, progress: null } : null;
  };
  window.addEventListener('redlnx:batch-undo-available', available);
  window.addEventListener('redlnx:batch-undo-cleared', cleared);
  window.addEventListener(DOWNLOAD_EVENT, download);

  const listeners = [];
  let disposed = false;
  const retainListener = (pending) => {
    void pending.then((off) => {
      if (disposed) {
        off?.();
        return;
      }
      listeners.push(off);
    });
  };
  if (typeof listen === 'function') {
    retainListener(listen('denoise-precompute-current', (event) => {
      const path = String(event?.payload || '');
      jobsStore.denoiseCurrentPath = path;
      // A photo boundary: the list and counters move with it, not with the
      // next poll.
      if (path) void refreshJobs();
    }));
    retainListener(listen('profiling-progress', (event) => {
      const payload = event?.payload || null;
      const finished = payload && Number(payload.percentage) >= 100;
      jobsStore.training = finished ? null : payload;
    }));
    retainListener(listen('processing-progress', (event) => {
      const payload = event?.payload || null;
      // A stopped run never reaches its total: its last event says so instead.
      const finished =
        payload &&
        (payload.status === 'cancelled' ||
          (payload.total > 0 &&
            Number(payload.completed) + Number(payload.failed) >= Number(payload.total)));
      jobsStore.processing = finished ? null : payload;
    }));
    retainListener(listen('runtime-install-progress', (event) => {
      if (jobsStore.download) jobsStore.download = { ...jobsStore.download, progress: event?.payload || null };
    }));
    // The embedding pass fetching its model: shown while the slot is free,
    // never over a download the user started.
    retainListener(listen('search-model-download', (event) => {
      const progress = event?.payload || null;
      const owned = jobsStore.download?.labelKey === SEARCH_MODEL_LABEL;
      if (progress && (owned || !jobsStore.download)) jobsStore.download = { labelKey: SEARCH_MODEL_LABEL, progress };
      else if (!progress && owned) jobsStore.download = null;
    }));
    retainListener(listen('engine-compile-progress', (event) => {
      const payload = event?.payload || null;
      jobsStore.engineCompile = payload?.finished ? null : payload;
    }));
  }

  return () => {
    disposed = true;
    polling = false;
    clearInterval(timer);
    window.removeEventListener('redlnx:batch-undo-available', available);
    window.removeEventListener('redlnx:batch-undo-cleared', cleared);
    window.removeEventListener(DOWNLOAD_EVENT, download);
    listeners.forEach((off) => off?.());
  };
}
