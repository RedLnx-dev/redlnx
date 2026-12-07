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

// Train island bridge (same contract as console-bridge). The wizard renders
// from core state and mutates nothing: writes are asked of app.js by
// CustomEvent, answered with `redlnx:train-data`.
import { invoke, listen } from '../../core/tauri.js';
import { elements } from '../../core/dom.js';

export { coreStore } from './store-bridge.js';
export { t } from './i18n.js';
export { invoke, listen };

// The inputs startTraining reads, so the island seeds its controls from them.
export const getStyleName = () => elements.trainStyleName?.value || '';
export const getDeep = () => Boolean(elements.trainDeepProfile?.checked);

export { resolveThumbnail } from '../../shared/thumbnails.js';
export { TRAINING_GENRE_CHOICES } from '../../features/training/plan.js';
export { computeToneBars, genreIconMarkup } from '../../features/packs/visuals.js';

export const libraryTrainSources = () => invoke('library_train_sources');
/// Every source picked for Train, from the catalog's own flags ({ kind, key, name }).
export const libraryTrainFlags = () => invoke('library_train_flags');
/// Unticks every picked source as one undoable operation; answers its id.
export const libraryTrainClear = () => invoke('library_train_clear');
export const libraryTrainIncludeSet = (kind, key, included) =>
  invoke('library_train_include_set', { kind, key, included });
/// The jobs of one scene type to invite a training on ({ scene, count, sources: [{ kind, key }] }), or null.
export const trainInvitation = () => invoke('train_invitation');

export const JPG_DECLARED_GENRES = ['wedding', 'concert', 'event', 'family', 'performance', 'sport', 'work'];
export const selectFolder = () => invoke('select_folder');
export const inspectJpgFolder = (folder) => invoke('inspect_jpg_folder', { folder });
export const trainFromJpgFolder = (folder, styleName, declaredGenre, declaredNote) =>
  invoke('train_from_jpg_folder', { folder, styleName, declaredGenre, declaredNote });
export const cancelProfiling = () => invoke('cancel_xmp_profiling');

export function onProfilingProgress(run) {
  let stop = null;
  let dropped = false;
  Promise.resolve(listen?.('profiling-progress', (event) => run(event.payload || {})))
    .then((off) => {
      if (dropped) off?.();
      else stop = off;
    })
    .catch(() => {});
  return () => {
    dropped = true;
    stop?.();
  };
}
const emit = (name, detail) => window.dispatchEvent(new CustomEvent(name, detail ? { detail } : undefined));

// Plan: prefill names and genres, then edit.
export const prepareLibraryPlan = (sources) => emit('redlnx:train-prepare-library-plan', { sources });
export const setSubstyleName = (id, name) => emit('redlnx:train-set-substyle-name', { id, name });
export const confirmGenre = (id) => emit('redlnx:train-confirm-genre', { id });
export const setRowGenre = (id, genre) => emit('redlnx:train-set-row-genre', { id, genre });

// Compose (s3) — feed the inputs startTraining reads, then start.
export const setName = (name) => emit('redlnx:train-set-name', { name });
export const setDeep = (enabled) => emit('redlnx:train-set-deep', { enabled });
export const setSelfImprove = (enabled) => emit('redlnx:train-set-self-improve', { enabled });
export const setPackDestination = (packId, packName) =>
  emit('redlnx:train-set-pack-destination', { packId, packName });
export const startTraining = () => emit('redlnx:train-start');
export const pauseTraining = () => emit('redlnx:train-pause');
export const cancelTraining = () => emit('redlnx:train-cancel');
// Subscribe to the canonical "training setup state changed, re-render" signal
// (emitted by trainingSetupController after every mutation). Returns unsubscribe.
export function onTrainData(run) {
  window.addEventListener('redlnx:train-data', run);
  return () => window.removeEventListener('redlnx:train-data', run);
}

// s4 live training signals mirrored from the existing startTraining (single
// source). The island renders progress + summary; training is unchanged.
export const trainingSnapshot = () => invoke('get_training_snapshot');
export function onTrainSnapshot(run) {
  const handler = (event) => run(event.detail || {});
  window.addEventListener('redlnx:train-snapshot', handler);
  return () => window.removeEventListener('redlnx:train-snapshot', handler);
}
export function onTrainResult(run) {
  const handler = (event) => run(event.detail || {});
  window.addEventListener('redlnx:train-result', handler);
  return () => window.removeEventListener('redlnx:train-result', handler);
}
// Live RAW preview stream (rolling thumbs) for the progress grid. Returns unsub.
export function onTrainStream(run) {
  window.addEventListener('redlnx:train-stream', run);
  return () => window.removeEventListener('redlnx:train-stream', run);
}
