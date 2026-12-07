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

import { ICONS } from '../../icons.js';
import { elements } from '../../core/dom.js';
import { state } from '../../core/state.js';
import { LAST_STYLE_KEY, setStoredValue } from '../../core/storage.js';
import { invoke } from '../../core/tauri.js';
import { basename } from '../../shared/path.js';
import { runAsyncFeedback } from '../../shared/actions.js';
import { escapeHtml } from '../../shared/html.js';
import { showToast } from '../../shared/toast.js';
import { t } from '../../i18n/index.js';
import { displayGenre } from './detail.helpers.js';
import { styleGenreKey, styleToken } from './visuals.js';

export function createStyleLibraryController({
  switchSection,
  updatePhotosStats,
  updatePostPackSummary
}) {
  function useStyle(style) {
    state.selectedStyleId = style.id;
    updateActiveStyleCard();
    // The Batch island re-renders its own preview from canonical state when this
    // selection lands (switchSection -> redlnx:section-changed); the retired vanilla
    // grid render is gone.
    updatePhotosStats();
    updatePostPackSummary();
    switchSection('post');
    showToast(t('styles.useInBatchToast', { name: style.name }), 'success');
  }

  async function handleExportSelectedStyle(button = elements.exportStyleBtn) {
    if (!state.selectedStyleId) {
      showToast(t('packs.selectStyleBeforeExport'), 'warning');
      return;
    }

    try {
      await runAsyncFeedback({
        button,
        pendingLabel: t('packs.exporting'),
        successLabel: t('packs.exported'),
        successMessage: (result) => {
          const modelNote = result?.model_copied ? t('packs.modelCopied') : t('packs.metadataExportOnly');
          return t('packs.styleExported', { path: result.output_path, modelNote });
        },
        errorMessage: (error) => {
          const message = String(error || t('common.unknown'));
          return message.toLowerCase().includes('cancel')
            ? null
            : t('packs.styleExportFailed', { message });
        },
        action: async () => invoke('export_style_bundle', { styleId: state.selectedStyleId })
      });
    } catch (error) {
      const message = String(error || t('common.unknown'));
      if (message.toLowerCase().includes('cancel')) {
        showToast(t('packs.styleExportCancelled'), 'info', { title: t('common.cancelled') });
      }
    }
  }

  function updateActiveStyleCard() {
    const style = state.availableStyles.find((item) => item.id === state.selectedStyleId);
    const activeStyleIcon = document.getElementById('active-style-icon');
    const activeStyleName = document.getElementById('active-style-name');
    const activeStyleDesc = document.getElementById('active-style-desc');

    if (style) {
      if (activeStyleIcon) {
        activeStyleIcon.innerHTML = styleToken(style);
      }
      if (activeStyleName) {
        activeStyleName.textContent = style.name;
      }
      if (activeStyleDesc) {
        activeStyleDesc.textContent = t('packs.activeStyleMeta', { genre: displayGenre(style.genre), confidence: style.confidence, count: style.training_info.photo_count.toLocaleString() });
      }
      if (elements.postActiveStyleName) {
        elements.postActiveStyleName.textContent = style.name;
      }
    } else {
      if (activeStyleIcon) {
        activeStyleIcon.innerHTML = ICONS.general();
      }
      if (activeStyleName) {
        activeStyleName.textContent = t('packs.noStyleSelected');
      }
      if (activeStyleDesc) {
        activeStyleDesc.textContent = t('packs.selectStyleFromList');
      }
      if (elements.postActiveStyleName) {
        elements.postActiveStyleName.textContent = t('home.none');
      }
    }

    updateOnboardingState();
    updateHomeSection();
  }

  function updateHomeSection() {
    window.dispatchEvent(new CustomEvent('redlnx:home-data'));
  }

  function updateOnboardingState() {
    const hasCustomProfile = state.availableStyles.some((style) => !style.is_builtin);
    const hasSelectedStyle = Boolean(state.selectedStyleId);
    const hasBatch = state.foundFiles.length > 0;

    elements.onboardCheckProfile?.classList.toggle('done', hasCustomProfile);
    elements.onboardCheckStyle?.classList.toggle('done', hasSelectedStyle);
    elements.onboardCheckBatch?.classList.toggle('done', hasBatch);
  }

  function renderWorkspaceInsights() {
    const hasPhotos = state.foundFiles.length > 0;

    if (elements.photosContextLine) {
      if (!hasPhotos) {
        elements.photosContextLine.textContent = t('packs.scenePending');
      } else {
        const tags = (state.photoContext.tags || []).slice(0, 5).join(', ') || t('packs.mixedScene');
        const confidence = state.photoContext.confidence ? `${state.photoContext.confidence}%` : '--';
        elements.photosContextLine.textContent = t('packs.sceneContext', { tags, confidence });
      }
    }
  }

  return {
    handleExportSelectedStyle,
    renderWorkspaceInsights,
    updateActiveStyleCard,
    updateHomeSection,
    updateOnboardingState,
    useStyle
  };
}
