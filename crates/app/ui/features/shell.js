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

import { ICONS } from '../icons.js';
import { bindRangeVisuals, elements, updateRangeVisual } from '../core/dom.js';
import { state } from '../core/state.js';
import { runAsyncFeedback } from '../shared/actions.js';
import { showToast } from '../shared/toast.js';

export function createShellController({
  cancelTraining,
  clearSelectedFolders,
  handleExportSelectedStyle,
  handleSelectFolder,
  openPath,
  renderSelectedFolders,
  pauseTraining,
  setTrainWizardStep,
  setupDropZone,
  startTraining,
  switchSection,
  validateTrainingForm
}) {
  function exposeGlobalUiActions() {
    window.openPath = openPath;
  }

  function injectNavIcons() {
    const emptyIcon = document.querySelector('.empty-icon');
    if (emptyIcon) emptyIcon.innerHTML = ICONS.library();
    const helpBtn = document.getElementById('help-btn');
    if (helpBtn) {
      helpBtn.innerHTML = ICONS.info(18);
    }
  }

  function setupEventListeners() {
    // Post load/process buttons + the post-pack-change shortcut lived on the vanilla
    // page that the BatchWizard island replaced — their binds are gone with the DOM
    // (the island drives load via redlnx:batch-* and process/export via the bridge).
    document.getElementById('home-go-train-btn')?.addEventListener('click', () => switchSection('train'));
    document.getElementById('home-go-post-btn')?.addEventListener('click', () => switchSection('post'));
    document.getElementById('home-go-styles-btn')?.addEventListener('click', () => switchSection('packs'));
    document.getElementById('home-go-liberation-btn')?.addEventListener('click', () => switchSection('liberation'));
    document.getElementById('open-folder-btn')?.addEventListener('click', async () => {
      if (state.selectedFolder) {
        try {
          await invoke('open_path', { path: state.selectedFolder });
        } catch (error) {
          showToast(`Could not open folder: ${state.selectedFolder}`, 'error');
        }
      }
    });
    document.getElementById('train-new-style-btn')?.addEventListener('click', () => switchSection('train'));

    bindRangeVisuals();
    document.getElementById('post-mask-strength')?.addEventListener('input', (event) => {
      const valueLabel = document.getElementById('mask-strength-val');
      if (valueLabel) {
        valueLabel.textContent = `${event.target.value}%`;
      }
      updateRangeVisual(event.target);
    });

    document.getElementById('post-style-strength')?.addEventListener('input', (event) => {
      const valueLabel = document.getElementById('style-strength-val');
      const descLabel = document.getElementById('style-strength-desc');
      const v = Number(event.target.value);
      if (valueLabel) {
        valueLabel.textContent = `${v}%`;
      }
      if (descLabel) {
        let text = '';
        if (v === 0) {
          text = 'Equalizing only — basic exposure, contrast & noise reduction. No creative style.';
        } else if (v <= 24) {
          text = 'Subtle touch — mild color and clarity adjustments from the photographer.';
        } else if (v <= 49) {
          text = 'Light style — gentle creative fingerprint, good for cautious workflows.';
        } else if (v <= 74) {
          text = 'Balanced — half creative style, half neutral. Safe starting point.';
        } else if (v <= 89) {
          text = 'Strong — most of the photographer\'s style applied. Vivid results.';
        } else {
          text = 'Full Alter Ego — complete creative signature. The photographer\'s full voice.';
        }
        descLabel.textContent = text;
      }
      updateRangeVisual(event.target);
    });

    setupDropZone();
    function setWizardHeaderExpanded(stepElement, expanded) {
      stepElement?.querySelector('.wizard-step-header')?.setAttribute('aria-expanded', String(expanded));
    }

    function workflowSection(stepElement) {
      return stepElement?.closest('.content-section')?.id || '';
    }

    // The vanilla Batch step-headers (#step-1..4) went with the promoted island, so
    // only the Train wizard drives accordion steps here now.
    function activateTrainWorkflowStep(stepElement) {
      if (workflowSection(stepElement) !== 'section-train') return false;
      if (!stepElement?.classList.contains('train-step') || stepElement.classList.contains('hidden')) return true;

      setTrainWizardStep(stepElement.id);
      return true;
    }

    function activateWorkflowStep(stepElement) {
      return activateTrainWorkflowStep(stepElement);
    }

    function activateWizardStep(stepElement) {
      if (!stepElement || stepElement.classList.contains('disabled')) return;
      const group = stepElement.parentElement;
      Array.from(group?.children || [])
        .filter((candidate) => candidate.classList?.contains('wizard-step'))
        .forEach((candidate) => {
          candidate.classList.remove('active');
          setWizardHeaderExpanded(candidate, false);
        });
      stepElement.classList.add('active');
      setWizardHeaderExpanded(stepElement, true);
    }
    document.querySelectorAll('.wizard-step-header').forEach((header) => {
      header.setAttribute('tabindex', '0');
      header.setAttribute('role', 'button');
      header.setAttribute('aria-expanded', 'false');
      header.addEventListener('click', (event) => {
        const step = event.currentTarget.parentElement;
        if (!activateWorkflowStep(step)) {
          activateWizardStep(step);
        }
      });
      header.addEventListener('keydown', (event) => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault();
          const step = event.currentTarget.parentElement;
          if (!activateWorkflowStep(step)) {
            activateWizardStep(step);
          }
        }
      });
    });
    document.querySelectorAll('.wizard-step.active > .wizard-step-header').forEach((header) => {
      header.setAttribute('aria-expanded', 'true');
    });
    elements.postAdvancedToggle?.addEventListener('click', () => elements.postAdvancedPanel.classList.toggle('hidden'));

    elements.exportStyleBtn?.addEventListener('click', (event) => handleExportSelectedStyle(event.currentTarget));


    // Display colour management — opt-in preview transform into the monitor
    // gamut. Kept in its own localStorage key (independent of the runtime-settings
    // payload, which mirrors the fixed Rust RuntimeSettings struct). The manual
    // edit store holds the live value and drives the preview re-render.
    const displayCmStored = (() => {
      try {
        return localStorage.getItem('redlnx.displayCm') === '1';
      } catch (_) {
        return false;
      }
    })();
    import('./manual-edit/state.js').then((m) => m.setDisplayCm(displayCmStored)).catch(() => {});

  }

  return {
    exposeGlobalUiActions,
    injectNavIcons,
    setupEventListeners
  };
}
