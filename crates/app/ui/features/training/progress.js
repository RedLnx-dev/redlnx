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

import { elements } from '../../core/dom.js';
import { state, TRAINING_PREVIEW_ENABLED } from '../../core/state.js';
import { invoke, listen } from '../../core/tauri.js';
import { syncRuntimeSettingsToBackend } from '../settings/index.js';
import { escapeHtml } from '../../shared/html.js';
import { setFooterStatus } from '../../shared/status.js';
import { showToast } from '../../shared/toast.js';
import { uiMotionEnabled } from '../../shared/motion-preference.js';
import { createTrainingPreviewController } from './preview.js';
import { completeTrainingReview } from './review.js';
import {
  makeTrainingPackId,
  packCollectionsFromBatches,
  packStylesFromResult,
  progressUpdateFromSnapshot,
  uniqueSubstyleName
} from './progress.helpers.js';

export function createTrainingProgressController({
  genreIconMarkup,
  getSelectedTrainingRows,
  loadStyles,
  renderToneBars,
  setTrainWizardStep,
  setTrainingSetupHidden,
  updateActiveStyleCard,
  validateTrainingForm
}) {
  const trainingPreviewController = createTrainingPreviewController();
  const {
    resetTrainingPreview,
    setTrainingPhaseBadge,
    updateProfilingProgressUI
  } = trainingPreviewController;

  // Train2 island bridges: the wizard renders progress/summary in the island, so
  // it mirrors these signals. The training itself is unchanged (single source).
  function emitTrainResult(result, meta = {}) {
    window.dispatchEvent(new CustomEvent('redlnx:train-result', { detail: { result, ...meta } }));
  }

  async function startTraining() {
    if (state.isTraining) return;

    const styleName = document.getElementById('train-style-name')?.value?.trim();
    const packDestination = state.trainingPackDestination?.packId && state.trainingPackDestination?.packName
      ? { ...state.trainingPackDestination }
      : null;
    const batches = getSelectedTrainingRows();
    const librarySources = librarySourceRefs(batches);

    if (!styleName || librarySources.length === 0) {
      showToast('Complete style name and source before profiling', 'warning');
      return;
    }

    state.isTraining = true;
    state.isTrainingPaused = false;
    state.activeAdvancedTraining = true;
    updateTrainingControls();
    validateTrainingForm();

    setTrainingSetupHidden(true);
    document.getElementById('train-step-3')?.classList.add('hidden');
    const progressStep = document.getElementById('train-step-2');
    progressStep?.classList.remove('hidden');
    activateTrainingStep('train-step-2', progressStep);
    setTrainingPhaseBadge('fast');
    if (elements.trainCurrentFile) {
      elements.trainCurrentFile.textContent = 'Preparing catalog scan...';
      elements.trainCurrentFile.title = '';
    }
    updateTrainingSubstyleStatus({
      label: styleName,
      phase: 'Pack signature',
      total: batches.length
    });
    resetTrainingPreview(
      TRAINING_PREVIEW_ENABLED
        ? 'Profiling started. Waiting for first RAW preview...'
        : 'Live preview disabled for speed'
    );
    setFooterStatus('Training style pack...', 'working');

    const profilingStart = Date.now();
    const deepProfileEnabled = Boolean(elements.trainDeepProfile?.checked);
    await syncRuntimeSettingsToBackend({ silent: true, refreshStatus: false });

    try {
      state.profilingProgressUnlisten = await listen('training-snapshot', (event) => {
        publishTrainingSnapshot(event.payload, profilingStart);
      });

      const usedNames = new Set();
      const plannedNames = batches.map((batch) =>
        uniqueSubstyleName(makeAdvancedSubstyleName(styleName, batch), usedNames));
      const packName = String(packDestination?.packName || styleName).trim();
      const packResult = await invoke('train_style_pack', {
        request: {
          librarySources,
          packName,
          packId: packDestination?.packId || makeTrainingPackId(packName),
          joinExisting: Boolean(packDestination?.packId),
          deepProfile: deepProfileEnabled,
          selfImprove: state.trainingSelfImprove,
          collections: packCollectionsFromBatches({ batches, plannedNames })
        }
      });

      const multiResults = (packResult.substyles || []).map((outcome) => outcome.result);
      const packSignatureResult = packResult.signature?.result || null;
      const result = packSignatureResult;

      await cleanupProfilingListener();
      state.isTraining = false;
      state.isTrainingPaused = false;
      state.activeAdvancedTraining = false;
      updateTrainingControls();
      resetTrainingPreview();
      hideTrainingSubstyleStatus();
      setTrainingSetupHidden(true);
      document.getElementById('train-step-2')?.classList.add('hidden');

      const reviewStep = document.getElementById('train-step-3');
      reviewStep?.classList.remove('hidden');
      activateTrainingStep('train-step-3', reviewStep);
      await completeTrainingReview({ genreIconMarkup, loadStyles, renderToneBars, updateActiveStyleCard }, result);
      await loadStyles();

      if (result?.style_id) {
        state.selectedStyleId = result.style_id;
        selectPackForStyle(result.style_id);
        updateActiveStyleCard();
      }

      setFooterStatus(`Training complete: pack signature + ${multiResults.length} substyles`, 'success', { autoResetMs: 3200 });
      emitTrainResult(result, {
        multi: multiResults.length > 1,
        substyles: multiResults.length,
        styles: packStylesFromResult(packResult),
        pack: packResult
      });
    } catch (error) {
      await cleanupProfilingListener();
      state.isTraining = false;
      state.isTrainingPaused = false;
      state.activeAdvancedTraining = false;
      updateTrainingControls();

      const message = String(error);
      if (message.toLowerCase().includes('cancel')) {
        setFooterStatus('Training cancelled', 'warning', { autoResetMs: 2600 });
        showToast('Profiling cancelled', 'warning');
      } else {
        setFooterStatus('Training failed', 'error', { autoResetMs: 3600 });
        showToast(`Profiling failed: ${message}`, 'error');
        console.error('Profiling error:', error);
      }

      document.getElementById('train-step-2')?.classList.add('hidden');
      setTrainingSetupHidden(false);
      activateTrainingStep('train-step-1c', document.getElementById('train-step-1c'));
      resetTrainingPreview();
      hideTrainingSubstyleStatus();
    } finally {
      validateTrainingForm();
    }
  }

  async function pauseTraining() {
    if (!state.isTraining) return;

    try {
      if (state.isTrainingPaused) {
        await invoke('resume_xmp_profiling');
        state.isTrainingPaused = false;
        setFooterStatus('Training resumed', 'working');
        showToast('Training resumed', 'success');
      } else {
        await invoke('pause_xmp_profiling');
        state.isTrainingPaused = true;
        setFooterStatus('Training paused', 'warning');
        showToast('Training paused. Click Resume to continue.', 'info');
      }
    } catch (error) {
      showToast(`Pause/resume failed: ${error}`, 'error');
    } finally {
      updateTrainingControls();
    }
  }

  async function cancelTraining() {
    if (state.isTraining) {
      try {
        await invoke('cancel_xmp_profiling');
      } catch (error) {
        console.error('Cancel profiling error:', error);
      }
    }

    state.isTraining = false;
    state.isTrainingPaused = false;
    state.activeAdvancedTraining = false;
    updateTrainingControls();
    await cleanupProfilingListener();
    resetTrainingPreview();
    hideTrainingSubstyleStatus();
    document.getElementById('train-step-2')?.classList.add('hidden');
    setTrainingSetupHidden(false);
    activateTrainingStep('train-step-1c', document.getElementById('train-step-1c'));
    validateTrainingForm();
    setFooterStatus('Training cancelled', 'warning', { autoResetMs: 2600 });
    showToast('Training cancelled', 'warning');
  }

  function publishTrainingSnapshot(snapshot, startedAt) {
    if (!snapshot) return;
    updateProfilingProgressUI(progressUpdateFromSnapshot(snapshot), startedAt);
    window.dispatchEvent(new CustomEvent('redlnx:train-snapshot', { detail: { snapshot, startedAt } }));
  }

  async function cleanupProfilingListener() {
    if (typeof state.profilingProgressUnlisten === 'function') {
      state.profilingProgressUnlisten();
      state.profilingProgressUnlisten = null;
    }
  }

  function activateTrainingStep(stepId, fallbackStep) {
    if (typeof setTrainWizardStep === 'function') {
      setTrainWizardStep(stepId);
      return;
    }
    scrollTrainingStepIntoView(fallbackStep);
  }

  function updateTrainingControls() {
    if (!elements.pauseTrainingBtn) return;

    const visible = Boolean(state.isTraining);
    elements.pauseTrainingBtn.classList.toggle('hidden', !visible);
    elements.pauseTrainingBtn.disabled = !visible;
    elements.pauseTrainingBtn.textContent = state.isTrainingPaused ? 'Resume Training' : 'Pause Training';
  }

  function updateTrainingSubstyleStatus({ label, phase = null, index = null, total = 0 }) {
    const node = document.getElementById('train-current-substyle');
    if (!node || total <= 1) return;

    const countLabel = Number.isFinite(index)
      ? `Substyle ${index}/${total}`
      : `${total} substyles queued`;
    const phaseLabel = phase || 'Substyle';
    node.classList.remove('hidden');
    node.innerHTML = `Current training: <span>${escapeHtml(countLabel)}</span><strong>${escapeHtml(label || phaseLabel)}</strong>${phase ? ` <em>${escapeHtml(phaseLabel)}</em>` : ''}`;
  }

  function hideTrainingSubstyleStatus() {
    const node = document.getElementById('train-current-substyle');
    if (!node) return;
    node.classList.add('hidden');
    node.innerHTML = '';
  }

  return {
    cancelTraining,
    cleanupProfilingListener,
    pauseTraining,
    startTraining
  };
}

// What a Library run sends about its corpus: nothing but which flagged
// sources it declares. Membership, develops and fingerprints are already
// indexed in the catalog and are resolved there, once, by the backend.
function librarySourceRefs(batches) {
  return batches
    .filter((batch) => batch?.source_kind && batch?.source_key)
    .map((batch) => ({ kind: batch.source_kind, key: batch.source_key }));
}

function makeAdvancedSubstyleName(baseStyleName, batch) {
  const base = String(baseStyleName || 'Personal Pack').trim();
  const custom = String(state.trainingSubstyleNames?.[batch?.id] || '').trim();
  const recommended = String(custom || batch?.recommended_style_name || batch?.label || 'Substyle').trim();
  if (!base) return recommended;
  if (recommended.toLowerCase().startsWith(base.toLowerCase())) return recommended;
  return `${base} - ${recommended}`;
}

function scrollTrainingStepIntoView(step) {
  window.requestAnimationFrame(() => {
    step?.scrollIntoView({ behavior: uiMotionEnabled() ? 'smooth' : 'auto', block: 'start' });
  });
}

function selectPackForStyle(styleId) {
  const pack = (state.packs || []).find((candidate) => (candidate.substyles || []).some((style) => style.id === styleId));
  if (pack) {
    state.selectedPackId = pack.id;
  }
}
