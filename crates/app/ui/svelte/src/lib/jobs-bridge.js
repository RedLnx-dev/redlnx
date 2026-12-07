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

import { invoke } from '../../core/tauri.js';

export { t } from './i18n.js';
export { jobPolicyMode } from '../../features/settings/job-policy.js';

export const governorStatus = () => invoke('governor_status');
export const jobPolicyList = () => invoke('job_policy_list');
export const undoBatchApply = (batchId) => invoke('undo_import_apply', { batchId });
export const recentOperations = (offset = 0, limit = 20) =>
  invoke('library_recent_operations', { offset, limit });
export const operationAction = (id, action, directory = null) =>
  invoke('library_operation_action', { id, action, directory });

export const ingestProgress = () => invoke('library_ingest_progress');
export const previewsProgress = () => invoke('library_previews_progress', { scope: null });
export const fingerprintProgress = () => invoke('library_fingerprint_progress');
export const importProgress = () => invoke('library_import_job_progress');
export const catalogImportProgress = () => invoke('library_catalog_import_progress');
export const photoMergeProgress = () => invoke('photo_merge_progress');
export const photoMergeCancel = () => invoke('photo_merge_cancel');
export const geotagProgress = () => invoke('geotag_progress');
export const semanticProgress = () => invoke('library_semantic_progress');
export const semanticPause = () => invoke('library_semantic_pause');
export const facesEmbedProgress = () => invoke('library_faces_embed_progress');
export const facesEmbedStart = () => invoke('library_faces_embed_start');
export const facesEmbedPause = () => invoke('library_faces_embed_pause');
export const missingScanProgress = () =>
  invoke('library_missing_scan_progress').then((status) => {
    const progress = status?.progress;
    if (!progress) return { progress: null };
    return {
      progress: {
        ...progress,
        done: progress.checked,
        pending: Math.max(0, progress.total - progress.checked),
      },
    };
  });
export const missingScanStart = () => invoke('library_missing_scan_start');
export const missingScanCancel = () => invoke('library_missing_scan_cancel');
export const denoisePrecomputeProgress = () => invoke('denoise_precompute_progress');
export const denoisePrecomputeCancel = () => invoke('denoise_precompute_cancel');
export const denoisePrecomputeEnqueue = (paths) => invoke('denoise_precompute_enqueue', { paths });
export const denoisePrecomputeProbe = (paths) => invoke('denoise_precompute_probe', { paths });
export const denoiseHoldRelease = (photoPath) => invoke('denoise_hold_release', { photoPath });

export const ingestStart = () => invoke('library_ingest_start');
export const ingestPause = () => invoke('library_ingest_pause');
export const previewsStart = () => invoke('library_previews_start', { scope: null });
export const previewsPause = () => invoke('library_previews_pause');
export const previewsRetryFailed = () => invoke('library_previews_retry_failed');
export const fingerprintStart = () => invoke('library_fingerprint_start');
export const fingerprintPause = () => invoke('library_fingerprint_pause');
export const importResume = () => invoke('library_import_resume', { jobId: null });
export const importPause = () => invoke('library_import_pause');

export const exportRunStatus = () => invoke('export_run_status');
export const exportRunPause = () => invoke('export_run_pause');
export const exportRunResume = () => invoke('export_run_resume');
export const exportRunStop = () => invoke('export_run_stop');
export const hotFolderStatus = () => invoke('hot_folder_status');
export const hotFolderPause = () => invoke('hot_folder_pause');
export const hotFolderResume = () => invoke('hot_folder_resume');
export const hotFolderStop = () => invoke('hot_folder_stop');

export const trainingPause = () => invoke('pause_xmp_profiling');
export const trainingResume = () => invoke('resume_xmp_profiling');
export const trainingCancel = () => invoke('cancel_xmp_profiling');
