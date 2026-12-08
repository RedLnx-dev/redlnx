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

// The app-wide vanilla state, observable: a shallow Proxy over a plain object
// whose set trap notifies after `state.x = y`. Same store contract as
// features/manual-edit/state.js (subscribe fires once and returns the
// unsubscribe; getState).
//
// A shallow Proxy misses in-place mutation (`state.settings.theme = 'x'`,
// `state.someArray.push(...)`): such call sites must call `notify()`.
import { DEFAULT_SETTINGS } from '../features/settings/constants.js';
import { readTrainingPreviewFlag } from './storage.js';

const listeners = new Set();

function notifyListeners() {
  for (const fn of listeners) {
    try {
      fn(state);
    } catch (err) {
      console.error('[core:state] subscriber threw', err);
    }
  }
}

export function notify() {
  notifyListeners();
}

export function subscribe(fn) {
  listeners.add(fn);
  try {
    fn(state);
  } catch (err) {
    console.error('[core:state] initial subscriber threw', err);
  }
  return () => listeners.delete(fn);
}

export function getState() {
  return state;
}

const baseState = {
  currentSection: 'home',
  availableStyles: [],
  selectedPackId: null,
  packs: [],
  selectedStyleId: null,
  selectedStyleIds: [],
  multiStyleEnabled: false,
  selectedFolder: null,
  selectedFolders: [],
  foundFiles: [],
  cullFiles: [],
  cullResults: [],
  cullRatings: {},
  cullThumbnails: {},
  cullThumbnailRequestId: 0,
  cullAnalysisRequestId: 0,
  cullAnalysisActive: false,
  cullAnalysisProgress: { current: 0, total: 0, file: '', step: '' },
  cullAnalysisStream: [],
  cullAnalysisPreviewRequestId: 0,
  lastCullAnalysisPreviewPath: null,
  lastCullAnalysisPreviewUpdateAt: 0,
  cullFilter: 'all',
  cullModalIndex: -1,
  cullModalLargeThumb: {},
  cullSceneModelLoaded: false,
  cullFaceModelLoaded: false,
  cullSceneModelStatus: '',
  cullFaceModelStatus: '',
  datasetSourceFolders: [],
  datasetFolderHistories: [],
  datasetTrainingHistory: [],
  datasetExportHistory: [],
  datasetHistoryTab: 'exports',
  datasetItems: [],
  userProfile: null,
  datasetLabels: {},
  datasetThumbnails: {},
  datasetPage: 0,
  datasetPageSize: 100,
  datasetActiveLabel: 'Portrait',
  datasetActiveTag: ['people'],
  datasetActiveStatus: 'confirmed',
  // Multi-axis brush "ink": the (axis,value) the spray stamps as a per-axis
  // override once a dataset is multi-axis. null = no ink (spray is a no-op).
  // The legacy datasetActiveLabel above stays the ink for non-multi-axis sets.
  datasetBrushAxis: null,
  datasetBrushValue: null,
  datasetToolMode: 'hand',
  datasetGridZoom: 1,
  datasetAnonymizationMode: 'metadataOnly',
  datasetUndoStack: [],
  datasetThumbnailRequestId: 0,
  currentWorkflowStep: 1,
  isProcessing: false,
  isTraining: false,
  isTrainingPaused: false,
  activeAdvancedTraining: false,
  lrcatAdvancedSuggestions: [],
  selectedLrcatAdvancedBatchIds: [],
  trainingSubstyleNames: {},
  trainingPackDestination: null,
  trainingSelfImprove: true,
  trainingPlanThumbnails: {},
  trainingPlanThumbnailRequestId: 0,
  photoContext: {
    genre: null,
    confidence: 0,
    tags: []
  },
  sessionTags: [],
  profilingProgressUnlisten: null,
  nativeDropUnlisten: null,
  trainingPreviewRequestId: 0,
  lastTrainingPreviewPath: null,
  lastTrainingPreviewUpdateAt: 0,
  trainingStreamPaths: [],
  trainingStreamThumbs: [],
  lastTrainingConsoleMessage: null,
  photoThumbnails: {},
  thumbnailRequestId: 0,
  postThumbnailHydrationActive: 0,
  postPreviewVisibleCount: 32,
  processingCurrentFile: null,
  processingStyleName: null,
  processingStatus: null,
  processingCompleted: 0,
  processingFailed: 0,
  styleCovers: {},
  styleDetails: {},
  settings: structuredClone(DEFAULT_SETTINGS)
};

export const state = new Proxy(baseState, {
  set(target, key, value) {
    if (target[key] === value) return true;
    target[key] = value;
    notifyListeners();
    return true;
  },
  deleteProperty(target, key) {
    if (!(key in target)) return true;
    delete target[key];
    notifyListeners();
    return true;
  },
});

export const RAW_EXTENSIONS = new Set([
  'cr2', 'cr3', 'crw', 'nef', 'nrw', 'arw', 'sr2', 'srf', 'dng', 'raf',
  'orf', 'ori', 'rw2', 'raw', 'pef', 'x3f', 'erf', 'mos', 'iiq', '3fr',
  'fff', 'rwl', 'kdc', 'dcr', 'srw', 'mrw', 'mef'
]);

export const BATCH_PHOTO_EXTENSIONS = new Set([
  ...RAW_EXTENSIONS, 'jpg', 'jpeg', 'png', 'tif', 'tiff', 'webp', 'heic', 'heif', 'avif', 'jxl',
]);

export const TRAINING_SETUP_STEP_IDS = ['train-step-1', 'train-step-1b', 'train-step-1c'];
export const TRAINING_PREVIEW_ENABLED = readTrainingPreviewFlag();
