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

//! RedLnx - Main Application JavaScript
//! Handles all UI interactions, navigation, and Tauri commands

import { cacheElements, updateRangeVisual } from './core/dom.js';
import {
  STYLE_COVER_STORAGE_KEY
} from './core/storage.js';
import { state } from './core/state.js';
import { listen } from './core/tauri.js';
import { initDesktopHardening } from './core/desktop-hardening.js';
import { applyStoredNativeTitleBar } from './features/settings/native-title-bar.js';
import { uiMotionEnabled } from './shared/motion-preference.js';
import { setFooterStatus } from './shared/status.js';
import { installStatusBus } from './shared/status-bus.js';
import { installActivityHeartbeat } from './shared/activity-heartbeat.js';
import { setLanguage, t } from './i18n/index.js';
import { createNavigationController } from './features/navigation.js';
import { createPackCatalogController } from './features/packs/catalog.js';
import { createStyleLibraryController } from './features/packs/library.js';
import { genreIconMarkup, renderToneBars, styleToken } from './features/packs/visuals.js';
import { createPostSelectionController } from './features/post/selection.js';
import { createShellController } from './features/shell.js';
import { createTrainingProgressController } from './features/training/progress.js';
import { createTrainingSetupController } from './features/training/setup.js';
import {
  applyTheme,
  loadRuntimeSettings,
  loadStoredSettings,
  loadSystemInfo,
  openPath
} from './features/settings/index.js';

let packCatalogController;
let styleLibraryController;

const { switchSection } = createNavigationController({
  updateHomeSection: (...args) => styleLibraryController.updateHomeSection(...args)
});

const trainingSetupController = createTrainingSetupController();

const {
  setTrainStyleName,
  setTrainDeepProfile,
  setTrainingSubstyleName,
  confirmTrainingGenre,
  setTrainingRowGenre,
  getSelectedTrainingRows,
  prepareLibraryTrainingPlan,
  setTrainingSetupHidden,
  validateTrainingForm
} = trainingSetupController;

const trainingProgressController = createTrainingProgressController({
  genreIconMarkup,
  getSelectedTrainingRows,
  loadStyles: (...args) => packCatalogController.loadStyles(...args),
  renderToneBars,
  setTrainWizardStep,
  setTrainingSetupHidden,
  updateActiveStyleCard: (...args) => styleLibraryController.updateActiveStyleCard(...args),
  validateTrainingForm
});

const {
  cancelTraining,
  pauseTraining,
  startTraining
} = trainingProgressController;

packCatalogController = createPackCatalogController({
  styleToken,
  updateHomeSection: (...args) => styleLibraryController.updateHomeSection(...args),
  useStyle: (...args) => styleLibraryController.useStyle(...args)
});

const {
  ensurePrimarySelections,
  loadStyles,
  renderPostPackSelectors,
  resolveAutoMatchedSubstyle,
  updatePostPackSummary
} = packCatalogController;

styleLibraryController = createStyleLibraryController({
  switchSection,
  updatePhotosStats: (...args) => postSelectionController.updatePhotosStats(...args),
  updatePostPackSummary: (...args) => packCatalogController.updatePostPackSummary(...args)
});

const {
  handleExportSelectedStyle,
  renderWorkspaceInsights,
  updateActiveStyleCard,
  updateHomeSection,
  updateOnboardingState
} = styleLibraryController;

// The folder->state photo-load writer the Svelte BatchWizard re-reads; the
// island drives it via redlnx:batch-* and calls processing/export directly.
const postSelectionController = createPostSelectionController({
  updateHomeSection: (...args) => styleLibraryController.updateHomeSection(...args),
  updateOnboardingState: (...args) => styleLibraryController.updateOnboardingState(...args)
});

const {
  clearSelectedFolders,
  handleSelectFolder,
  handleSelectFolders,
  renderSelectedFolders,
  setupDropZone,
  updatePhotosStats
} = postSelectionController;

const shellController = createShellController({
  cancelTraining,
  clearSelectedFolders,
  handleExportSelectedStyle,
  handleSelectFolder,
  handleSelectFolders,
  openPath,
  renderSelectedFolders,
  pauseTraining,
  setTrainWizardStep,
  setupDropZone,
  startTraining,
  switchSection,
  validateTrainingForm
});

const {
  exposeGlobalUiActions,
  injectNavIcons,
  setupEventListeners
} = shellController;

// Initialize Application
document.addEventListener('DOMContentLoaded', () => {
  initDesktopHardening();
  void applyStoredNativeTitleBar().catch((error) => console.warn('Unable to apply native title bar preference:', error));
  injectNavIcons();
  cacheElements();
  setupEventListeners();
  // Bridge from the Svelte AppShell nav: a nav click dispatches
  // 'redlnx:navigate'; route it through the canonical switchSection (which writes
  // state.currentSection and echoes 'redlnx:section-changed' back to the nav).
  window.addEventListener('redlnx:navigate', (event) => switchSection(event.detail.section));
  // Train wizard writes go to the setup/progress controllers; the island
  // re-reads on 'redlnx:train-data' (from here and validateTrainingForm).
  const onTrainAction = (run) => async (event) => {
    await run(event.detail || {});
    window.dispatchEvent(new CustomEvent('redlnx:train-data'));
  };
  window.addEventListener('redlnx:train-prepare-library-plan', onTrainAction(({ sources }) => prepareLibraryTrainingPlan(sources)));
  window.addEventListener('redlnx:train-set-substyle-name', onTrainAction(({ id, name }) => setTrainingSubstyleName(id, name)));
  window.addEventListener('redlnx:train-confirm-genre', onTrainAction(({ id }) => confirmTrainingGenre(id)));
  window.addEventListener('redlnx:train-set-row-genre', onTrainAction(({ id, genre }) => setTrainingRowGenre(id, genre)));
  window.addEventListener('redlnx:train-set-name', onTrainAction(({ name }) => setTrainStyleName(name)));
  window.addEventListener('redlnx:train-set-deep', onTrainAction(({ enabled }) => setTrainDeepProfile(enabled)));
  window.addEventListener('redlnx:train-set-pack-destination', onTrainAction(({ packId, packName }) => {
    state.trainingPackDestination = packId && packName ? { packId, packName } : null;
  }));
  window.addEventListener('redlnx:train-set-self-improve', onTrainAction(({ enabled }) => {
    state.trainingSelfImprove = Boolean(enabled);
  }));
  // Start stays in Train2: the wizard advances to its own progress/summary steps
  // and mirrors the live signals. Training itself is the existing single source.
  window.addEventListener('redlnx:train-start', () => void startTraining());
  window.addEventListener('redlnx:train-pause', () => void pauseTraining());
  window.addEventListener('redlnx:train-cancel', () => void cancelTraining());
  // Batch wizard photo loads go through the selection controller; the island
  // re-reads on 'redlnx:batch-data' and calls processing commands itself.
  const onBatchAction = (run) => async (event) => {
    await run(event.detail || {});
    window.dispatchEvent(new CustomEvent('redlnx:batch-data'));
  };
  window.addEventListener('redlnx:batch-pick-folder', onBatchAction(() => handleSelectFolder()));
  window.addEventListener('redlnx:batch-pick-folders', onBatchAction(() => handleSelectFolders()));
  const echoPacksData = () => window.dispatchEvent(new CustomEvent('redlnx:packs-data'));
  window.addEventListener('redlnx:packs-refresh', async () => {
    await loadStyles();
    echoPacksData();
  });
  // The backend changes the styles on its own (the refit after a start) and
  // what a style learned from the corrections: the same reload.
  listen?.('style-library-changed', () => window.dispatchEvent(new CustomEvent('redlnx:packs-refresh')));
  listen?.('style-learning-changed', () => window.dispatchEvent(new CustomEvent('redlnx:packs-refresh')));
  exposeGlobalUiActions();
  // Single host registration of the backend-to-footer status bus: from here the
  // footer is the app's pulse (import/index/preview/export/cull) on every page.
  installStatusBus();
  // Governor activity heartbeat: debounced in-app input signal.
  installActivityHeartbeat();
  initializeApp();
});

function setTrainWizardStep(stepId) {
  const stepOrder = ['train-step-1', 'train-step-1b', 'train-step-1c', 'train-step-2', 'train-step-3'];
  const activeIndex = stepOrder.indexOf(stepId);

  document.querySelectorAll('.train-step').forEach((step) => {
    const stepIndex = stepOrder.indexOf(step.id);
    const isActive = step.id === stepId;
    step.classList.toggle('active', isActive);
    step.classList.toggle('completed', activeIndex >= 0 && stepIndex >= 0 && stepIndex < activeIndex);
    step.querySelector('.wizard-step-header')?.setAttribute('aria-expanded', String(isActive));
  });

  anchorWorkflowStep(document.getElementById(stepId), 'train');
}

function anchorWorkflowStep(step, sectionId) {
  if (!step || step.classList.contains('hidden') || state.currentSection !== sectionId) return;

  const scrollToStep = () => {
    if (state.currentSection !== sectionId) return;
    step.scrollIntoView({
      block: 'start',
      inline: 'nearest',
      behavior: uiMotionEnabled() ? 'smooth' : 'auto'
    });
  };

  if (typeof window.requestAnimationFrame === 'function') {
    window.requestAnimationFrame(scrollToStep);
  } else {
    setTimeout(scrollToStep, 0);
  }
}

// Initialize App
async function initializeApp() {
  setFooterStatus(t('post.loadingWorkspace'), 'working');
  loadStoredSettings();
  loadStoredStyleCovers();
  await loadRuntimeSettings();
  applyTheme(state.settings.theme);
  setLanguage(state.settings.language);

  const initTasks = await Promise.allSettled([loadStyles(), loadSystemInfo()]);
  ['loadStyles', 'loadSystemInfo'].forEach((taskName, index) => {
    if (initTasks[index]?.status === 'rejected') {
      console.warn(`Initialization task failed: ${taskName}`, initTasks[index].reason);
    }
  });
  renderSelectedFolders();
  updateOnboardingState();
  updateHomeSection();
  setFooterStatus(t('common.ready'), 'success', { autoResetMs: 1800 });
}

function loadStoredStyleCovers() {
  try {
    const raw = window.localStorage.getItem(STYLE_COVER_STORAGE_KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw);
    if (parsed && typeof parsed === 'object') {
      state.styleCovers = parsed;
    }
  } catch (error) {
    console.warn('Unable to restore style covers:', error);
  }
}
