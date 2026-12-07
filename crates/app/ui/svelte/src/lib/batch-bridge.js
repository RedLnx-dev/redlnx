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

// Export island bridge (same contract as train-bridge). The page renders from
// core state; photo loads are asked of app.js by CustomEvent, answered with
// `redlnx:batch-data`. Processing calls the Tauri commands directly.
import { invoke, listen } from '../../core/tauri.js';
import { loadPhotoPreviews, PreviewPurpose } from '../../shared/previews.js';
import { t } from './i18n.js';

export { coreStore } from './store-bridge.js';
export { invoke, listen };

// Pure post data-layer reused verbatim — one implementation shared with the
// vanilla grid/compare (preview.js) and the trainer-style helpers.
export {
  displaySceneTag,
  inferCameraBrands,
  inferPhotoTags,
} from '../../features/post/preview.helpers.js';
export { renderStyleSample, sampleInfo } from '../../features/post/style-samples.js';
export {
  POST_PREVIEW_THUMBNAIL_SIZE,
  POST_PREVIEW_THUMBNAIL_FALLBACK_SIZE,
} from '../../features/post/preview.constants.js';
export { resolveThumbnail } from '../../shared/thumbnails.js';
export { basename, dirname, extension } from '../../shared/path.js';
export { computeToneBars } from '../../features/packs/visuals.js';
// The shared i18n instance; nested molecules import it from here, since
// `../../i18n/…` resolves only from a top-level src/ file.
export { t } from './i18n.js';
export { showToast } from '../../shared/toast.js';

const emit = (name, detail) => window.dispatchEvent(new CustomEvent(name, detail ? { detail } : undefined));

// Load photos. The host runs the existing selection controller (folder merge,
// RAW filter, dedup, context detect) and writes state.foundFiles, then echoes
// redlnx:batch-data.
export const pickFolder = () => emit('redlnx:batch-pick-folder');

// Canonical "post state changed, re-read" signal (echoed by the host after every
// load mutation). Returns unsubscribe.
export function onBatchData(run) {
  window.addEventListener('redlnx:batch-data', run);
  return () => window.removeEventListener('redlnx:batch-data', run);
}

export const renderViewerPreview = (paths) => loadPhotoPreviews(paths, PreviewPurpose.Viewer);

export const planBatchApply = (styleId, photos, styleStrength = 100, uniform = false) =>
  invoke('plan_import_apply', { styleId, photos, styleStrength, uniform });
export const cancelBatchApply = () => invoke('cancel_import_apply');
// The photos whose develop is not neutral, which an apply starts over.
export const adjustedPhotos = (photos) => invoke('adjusted_photos', { photos });
// The plan's RAW reads: { completed, total, current } with the photo last read.
// A style apply's passes, as `import-apply-progress` names them; the reading
// is the style's own.
const APPLY_PHASES = {
  white: 'post.applyPhaseWhite',
  balancing: 'post.applyPhaseBalancing',
  writing: 'post.applyPhaseWriting',
};
export const applyPhaseLabel = (phase) => t(APPLY_PHASES[phase] ?? 'post.exportStyling');

export const onBatchApplyProgress = (run) => listen('import-apply-progress', (event) => run(event.payload || {}));
export const commitBatchApply = (plan) => invoke('commit_import_apply', { plan });
export const undoBatchApply = (batchId) => invoke('undo_import_apply', { batchId });
