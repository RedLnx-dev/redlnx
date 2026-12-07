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

import { clampNumber } from '../shared/utils.js';

export const elements = {};

export function cacheElements() {
  elements.sections = document.querySelectorAll('.content-section');

  elements.onboardCheckProfile = document.getElementById('onboard-check-profile');
  elements.onboardCheckStyle = document.getElementById('onboard-check-style');
  elements.onboardCheckBatch = document.getElementById('onboard-check-batch');

  elements.activeStyleCard = document.getElementById('active-style-card');
  elements.selectFolderBtn = document.getElementById('select-folder-btn');
  elements.selectFoldersBtn = document.getElementById('select-folders-btn');
  elements.clearFoldersBtn = document.getElementById('clear-folders-btn');
  elements.selectedFolderPath = document.getElementById('selected-folder-path');
  elements.selectedFoldersList = document.getElementById('selected-folders-list');
  elements.dropZone = document.getElementById('drop-zone');
  elements.photosPreview = document.getElementById('photos-preview');
  elements.photosPreviewActions = document.getElementById('photos-preview-actions');
  elements.photosStats = document.getElementById('photos-stats');
  elements.photosContextLine = document.getElementById('photos-context-line');
  elements.postActiveStyleName = document.getElementById('post-active-style-name');
  elements.postAutoLevel = document.getElementById('post-auto-level');

  elements.progressFill = document.getElementById('progress-fill-large');
  elements.progressPercent = document.getElementById('progress-percent');
  elements.progressCurrent = document.getElementById('progress-current');
  elements.progressTotal = document.getElementById('progress-total');
  elements.processPreviewPanel = document.getElementById('process-preview-panel');
  elements.processPreviewGrid = document.getElementById('process-preview-grid');
  elements.processPreviewMeta = document.getElementById('process-preview-meta');

  elements.visualPacksGrid = document.getElementById('visual-packs-grid');
  elements.packSearch = document.getElementById('pack-search');
  elements.packOverviewPanel = document.getElementById('pack-overview-panel');
  elements.packOverviewEmpty = document.getElementById('pack-overview-empty');
  elements.packOverviewContent = document.getElementById('pack-overview-content');
  elements.packName = document.getElementById('pack-name');
  elements.packMeta = document.getElementById('pack-meta');
  elements.packSubstylesList = document.getElementById('pack-substyles-list');

  elements.substyleDetailPanel = document.getElementById('substyle-detail-panel');
  elements.substyleDetailEmpty = document.getElementById('substyle-detail-empty');
  elements.substyleDetailContent = document.getElementById('substyle-detail-content');

  elements.postPackPicker = document.getElementById('post-pack-picker');
  elements.postSubstylePanel = document.getElementById('post-substyle-panel');
  elements.postSubstylePicker = document.getElementById('post-substyle-picker');
  elements.postMultiStylePanel = document.getElementById('post-multi-style-panel');
  elements.postEnableMultiStyle = document.getElementById('post-enable-multi-style');
  elements.postMultiStyleList = document.getElementById('post-multi-style-list');
  elements.postMultiStyleNote = document.getElementById('post-multi-style-note');
  elements.postAdvancedToggle = document.getElementById('post-advanced-toggle');
  elements.postAdvancedPanel = document.getElementById('post-advanced-panel');
  elements.startProcessBtn = document.getElementById('start-process-btn');

  elements.visualPacksGrid = document.getElementById('visual-packs-grid');
  elements.trainImageStream = document.getElementById('train-image-stream');
  elements.trainStreamEmpty = document.getElementById('train-stream-empty');
  elements.trainConsole = document.getElementById('train-console');
  elements.trainConsoleLast = document.getElementById('train-console-last');
  elements.trainPercent = document.getElementById('train-percent');
  elements.trainParsedCount = document.getElementById('train-parsed-count');
  elements.trainTotalCount = document.getElementById('train-total-count');
  elements.trainClusters = document.getElementById('train-clusters');
  elements.trainEtaHealth = document.getElementById('train-eta-health');
  elements.gotoStep3 = document.getElementById('goto-step-3');

  elements.builtinStylesGrid = document.getElementById('builtin-styles-grid');
  elements.userStylesGrid = document.getElementById('user-styles-grid');
  elements.styleDetailPanel = document.getElementById('style-detail-panel');
  elements.detailEmpty = document.getElementById('detail-empty');
  elements.detailContent = document.getElementById('detail-content');
  elements.exportStyleBtn = document.getElementById('export-style-btn');
  elements.detailModelPath = document.getElementById('detail-model-path');
  elements.styleSearch = document.getElementById('style-search');
  elements.genreFilter = document.getElementById('genre-filter');

  elements.trainStyleName = document.getElementById('train-style-name');
  elements.trainDeepProfile = document.getElementById('train-deep-profile');
  elements.pauseTrainingBtn = document.getElementById('pause-training-btn');
  elements.trainPhaseBadge = document.getElementById('train-phase-badge');
  elements.trainCurrentFile = document.getElementById('train-current-file');
  elements.trainPreviewImage = document.getElementById('train-preview-image');
  elements.trainPreviewPlaceholder = document.getElementById('train-preview-placeholder');


  elements.settingsDevice = document.getElementById('settings-device');
  elements.settingsEngineList = document.getElementById('settings-engine-list');
  elements.settingsBatchSize = document.getElementById('settings-batch-size');
  elements.settingsWorkers = document.getElementById('settings-workers');
  elements.settingsHddSafe = document.getElementById('settings-hdd-safe');
  elements.settingsOverwritePolicy = document.getElementById('settings-overwrite-policy');
  elements.settingsBackupXmp = document.getElementById('settings-backup-xmp');
  elements.settingsMaskThreshold = document.getElementById('settings-mask-threshold');
  elements.settingsMaskThresholdVal = document.getElementById('settings-mask-threshold-val');
  elements.settingsAutosave = document.getElementById('settings-autosave');
  elements.settingsTheme = document.getElementById('settings-theme');
  elements.settingsLang = document.getElementById('settings-lang');

  elements.postCompareModal = document.getElementById('post-compare-modal');
  elements.postCompareTitle = document.getElementById('post-compare-title');
  elements.postCompareMeta = document.getElementById('post-compare-meta');
  elements.postCompareBefore = document.getElementById('post-compare-before');
  elements.postCompareAfter = document.getElementById('post-compare-after');
  elements.postCompareTone = document.getElementById('post-compare-tone');
  elements.postComparePrev = document.getElementById('post-compare-prev');
  elements.postCompareNext = document.getElementById('post-compare-next');
  elements.postComparePosition = document.getElementById('post-compare-position');
  elements.closePostCompareBtn = document.getElementById('close-post-compare');
  elements.postXmpSuccessModal = document.getElementById('post-xmp-success-modal');
  elements.closePostXmpSuccessBtn = document.getElementById('close-post-xmp-success');
  elements.postXmpSuccessDoneBtn = document.getElementById('post-xmp-success-done');

  elements.statusIndicator = document.getElementById('system-status');
  elements.statusText = document.getElementById('status-text');
}

export function bindRangeVisuals() {
  document.querySelectorAll('input[type="range"]').forEach((input) => {
    updateRangeVisual(input);
    input.addEventListener('input', () => updateRangeVisual(input));
    input.addEventListener('change', () => updateRangeVisual(input));
  });
}

export function updateRangeVisual(input) {
  if (!input) return;
  const min = Number(input.min || 0);
  const max = Number(input.max || 100);
  const value = Number(input.value || min);
  const pct = max > min ? ((value - min) / (max - min)) * 100 : 0;
  input.style.setProperty('--range-progress', `${clampNumber(pct, 0, 100)}%`);
}

export function refreshRangeVisuals() {
  document.querySelectorAll('input[type="range"]').forEach(updateRangeVisual);
}
