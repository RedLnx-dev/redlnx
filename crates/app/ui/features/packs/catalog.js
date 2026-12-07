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
import { state } from '../../core/state.js';
import {
  getStoredValue,
  LAST_STYLE_KEY,
  setStoredValue
} from '../../core/storage.js';
import { fileSrc, invoke } from '../../core/tauri.js';
import { confirmDialog } from '../../shared/confirm.js';
import { escapeHtml } from '../../shared/html.js';
import { showToast } from '../../shared/toast.js';
import { t } from '../../i18n/index.js';
import {
  displayGenre,
  displayPackCreator,
  displayStyleTag,
  generateCoverGradient,
  isCoverImagePath,
  renderMiniToneBars
} from './catalog.helpers.js';
import { packStyleCountLabel } from './visuals.js';

export function createPackCatalogController({ styleToken, updateHomeSection, useStyle }) {
  let activeRenameOverlay = null;
  // The pieces beside the library that could not be read, told once until they change.
  let shownReadErrors = '';

  async function loadStyles() {
    try {
      const styles = await invoke('get_available_styles');
      state.availableStyles = styles;
      const readErrors = [...new Set(styles.flatMap((style) => style.read_errors || []))].join('\n');
      if (readErrors && readErrors !== shownReadErrors) showToast(t('packs.readFailed', { error: readErrors }), 'error');
      shownReadErrors = readErrors;

      if (!state.selectedStyleId) {
        try {
          const lastId = getStoredValue(LAST_STYLE_KEY);
          if (lastId && styles.some((style) => style.id === lastId)) {
            state.selectedStyleId = lastId;
          }
        } catch (_) {}
      }

      state.packs = groupStylesIntoPacks(styles);
      ensurePrimarySelections();
      renderPostPackSelectors();
      updateReviewButtonState();
      window.dispatchEvent(new CustomEvent('redlnx:home-data'));
      window.dispatchEvent(new CustomEvent('redlnx:packs-data'));
    } catch (error) {
      showToast(t('packs.loadFailed'), 'error');
      console.error('Error loading styles:', error);
      state.availableStyles = [];
      state.packs = [];
      renderPostPackSelectors();
      window.dispatchEvent(new CustomEvent('redlnx:home-data'));
      window.dispatchEvent(new CustomEvent('redlnx:packs-data'));
    }
  }

  // Build the "trained Apr 27 / 245 photos" suffix shown next to each
  // substyle in the post-produce dropdown. Skips the photo count if the
  // style was never trained (built-ins have photo_count=0). Returns an
  // empty string when neither piece of metadata is available.
  function formatSubstyleMeta(style) {
    const parts = [];
    const iso = style?.created_at;
    if (iso) {
      const date = new Date(iso);
      if (!Number.isNaN(date.getTime())) {
        parts.push(t('packs.trainedDate', { date: date.toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' }) }));
      }
    }
    const photoCount = style?.training_info?.photo_count;
    if (photoCount && photoCount > 0) {
      parts.push(t('packs.photoCount', { count: photoCount, plural: photoCount === 1 ? '' : 's' }));
    }
    return parts.join(' / ');
  }

  function groupStylesIntoPacks(styles) {
    const packs = [];
    const builtin = styles.filter((style) => style.is_builtin);
    const user = styles.filter((style) => !style.is_builtin);

    if (builtin.length > 0) {
      packs.push({
        id: 'builtin',
        name: 'RedLnx Essentials',
        creator: 'RedLnx',
        is_builtin: true,
        substyles: sortPackSubstyles(builtin)
      });
    }

    const userPacks = new Map();
    for (const style of user) {
      const packId = style.pack_id || 'legacy-user';
      const packName = style.pack_name || t('packs.myPersonalPack');
      if (!userPacks.has(packId)) {
        userPacks.set(packId, {
          id: packId,
          name: packName,
          creator: style.is_imported ? 'imported' : 'you',
          is_builtin: false,
          is_imported: Boolean(style.is_imported),
          substyles: []
        });
      }
      userPacks.get(packId).substyles.push(style);
    }

    const sortedUserPacks = Array.from(userPacks.values())
      .map((pack) => ({ ...pack, substyles: sortPackSubstyles(pack.substyles) }))
      .sort((a, b) => latestPackTimestamp(b).localeCompare(latestPackTimestamp(a)) || a.name.localeCompare(b.name));

    packs.push(...sortedUserPacks);

    return packs;
  }

  function sortPackSubstyles(substyles) {
    return [...substyles].sort((a, b) => {
      const defaultOrder = Number(Boolean(b.is_pack_default)) - Number(Boolean(a.is_pack_default));
      if (defaultOrder !== 0) return defaultOrder;
      return String(a.name || '').localeCompare(String(b.name || ''));
    });
  }

  function latestPackTimestamp(pack) {
    return pack.substyles
      .map((style) => style.created_at || '')
      .sort()
      .pop() || '';
  }

  function packIdForStyle(style) {
    if (!style) return null;
    if (style.is_builtin) return 'builtin';
    return style.pack_id || 'legacy-user';
  }

  function ensurePrimarySelections() {
    if (!Array.isArray(state.packs) || state.packs.length === 0) {
      state.selectedPackId = null;
      state.selectedStyleId = null;
      return;
    }

    if (!state.selectedPackId || !state.packs.some((pack) => pack.id === state.selectedPackId)) {
      const lastStyle = state.availableStyles.find((style) => style.id === state.selectedStyleId);
      if (lastStyle) {
        state.selectedPackId = packIdForStyle(lastStyle) || state.packs[0].id;
      } else {
        state.selectedPackId = state.packs[0].id;
      }
    }

    let pack = state.packs.find((candidate) => candidate.id === state.selectedPackId) || state.packs[0];
    if (!pack) return;

    if (state.selectedStyleId && !pack.substyles.some((style) => style.id === state.selectedStyleId)) {
      const selectedStyle = state.availableStyles.find((style) => style.id === state.selectedStyleId);
      const selectedStylePackId = packIdForStyle(selectedStyle);
      const selectedStylePack = state.packs.find((candidate) => candidate.id === selectedStylePackId);
      if (selectedStylePack) {
        state.selectedPackId = selectedStylePack.id;
        pack = selectedStylePack;
      }
    }

    if (!state.selectedStyleId || !pack.substyles.some((style) => style.id === state.selectedStyleId)) {
      state.selectedStyleId = resolveAutoMatchedSubstyle(pack)?.id || pack.substyles[0]?.id || null;
    }
  }

  function getPackCoverStyle(pack) {
    const selected = pack.substyles.find((style) => style.id === state.selectedStyleId);
    if (selected && getStyleCoverPath(selected)) return selected;

    return pack.substyles.find((style) => getStyleCoverPath(style))
      || selected
      || pack.substyles[0]
      || {};
  }

  function formatPackStyleCount(pack) {
    return packStyleCountLabel(pack.substyles[0], pack.substyles.length);
  }

  function renderPostPackSelectors() {
    if (!elements.postPackPicker || !elements.postSubstylePicker) return;

    elements.postPackPicker.innerHTML = state.packs.map((pack) => {
      const isBuiltin = Boolean(pack.is_builtin);
      const lead = getPackCoverStyle(pack);
      const adjustment = lead.adjustment_preview || {};
      const coverPath = getStyleCoverPath(lead);
      const coverSrc = fileSrc(coverPath);
      const avgConfidence = Math.round(pack.substyles.reduce((sum, item) => sum + (item.confidence || 0), 0) / (pack.substyles.length || 1));
      const selected = pack.id === state.selectedPackId;
      return `
        <button type="button" class="post-pack-card ${selected ? 'selected' : ''}" data-post-pack-id="${escapeHtml(pack.id)}" aria-pressed="${selected ? 'true' : 'false'}">
          <span class="post-pack-card-cover" style="${generateCoverGradient(adjustment, isBuiltin)}">
            ${coverSrc ? `<img src="${coverSrc}" alt="${escapeHtml(lead.name || pack.name)} cover">` : ''}
            <span class="post-pack-card-badge">${escapeHtml(isBuiltin ? t('packs.builtIn') : t('packs.userTrained'))}</span>
            <span class="post-pack-card-conf">${avgConfidence}%</span>
          </span>
          <span class="post-pack-card-body">
            <span class="post-pack-card-name">${escapeHtml(pack.name)}</span>
            <span class="post-pack-card-meta">${escapeHtml(displayPackCreator(pack.creator))} &middot; ${escapeHtml(formatPackStyleCount(pack))}</span>
          </span>
        </button>
      `;
    }).join('');

    elements.postPackPicker.querySelectorAll('[data-post-pack-id]').forEach((card) => {
      card.addEventListener('click', () => selectPostPack(card.dataset.postPackId));
    });

    const pack = state.packs.find((candidate) => candidate.id === state.selectedPackId);
    if (pack) {
      syncMultiStyleSelection(pack, { seedIfEmpty: state.multiStyleEnabled });
      elements.postSubstylePanel?.classList.remove('hidden');
      elements.postSubstylePicker.innerHTML = `
        <button type="button" class="post-substyle-card ${state.selectedStyleId ? '' : 'selected'}" data-post-substyle-id="" aria-pressed="${state.selectedStyleId ? 'false' : 'true'}">
          <span class="post-substyle-card-body">
            <span class="post-substyle-card-name">${escapeHtml(t('post.autoMatch'))}</span>
            <span class="post-substyle-card-meta">${escapeHtml(t('packs.ready'))}</span>
          </span>
        </button>
        ${pack.substyles.map((style) => {
          const meta = formatSubstyleMeta(style) || displayGenre(style.genre);
          const coverPath = getStyleCoverPath(style);
          const coverSrc = fileSrc(coverPath);
          const selected = style.id === state.selectedStyleId;
          return `
            <button type="button" class="post-substyle-card ${selected ? 'selected' : ''}" data-post-substyle-id="${escapeHtml(style.id)}" aria-pressed="${selected ? 'true' : 'false'}">
              <span class="post-substyle-card-cover ${coverSrc ? '' : 'empty'}">
                ${coverSrc ? `<img src="${coverSrc}" alt="${escapeHtml(style.name)} cover">` : `<span>${styleToken(style)}</span>`}
              </span>
              <span class="post-substyle-card-body">
                <span class="post-substyle-card-name">${escapeHtml(style.name)}</span>
                ${meta ? `<span class="post-substyle-card-meta">${escapeHtml(meta)}</span>` : ''}
              </span>
            </button>
          `;
        }).join('')}
      `;
      elements.postSubstylePicker.querySelectorAll('[data-post-substyle-id]').forEach((card) => {
        card.addEventListener('click', () => selectPostSubstyle(card.dataset.postSubstyleId));
      });

      if (elements.postMultiStylePanel && elements.postEnableMultiStyle && elements.postMultiStyleList) {
        elements.postMultiStylePanel.classList.remove('hidden');
        elements.postEnableMultiStyle.checked = Boolean(state.multiStyleEnabled);
        elements.postEnableMultiStyle.onchange = handlePostMultiStyleToggle;
        elements.postMultiStyleList.innerHTML = state.multiStyleEnabled
          ? pack.substyles.map((style) => {
              const checked = state.selectedStyleIds.includes(style.id);
              return `
                <label class="post-multi-style-item">
                  <input type="checkbox" value="${style.id}" ${checked ? 'checked' : ''}>
                  <span>${escapeHtml(style.name)}</span>
                </label>
              `;
            }).join('')
          : '';
        elements.postMultiStyleList.querySelectorAll('input[type="checkbox"]').forEach((input) => {
          input.addEventListener('change', handlePostMultiStylePick);
        });
        if (elements.postMultiStyleNote) {
          elements.postMultiStyleNote.textContent = state.multiStyleEnabled
            ? t('packs.stylesSelected', { count: state.selectedStyleIds.length, plural: state.selectedStyleIds.length === 1 ? '' : 's' })
            : t('post.multiStyleNote');
        }
      }
    } else {
      elements.postSubstylePanel?.classList.add('hidden');
      elements.postSubstylePicker.innerHTML = '';
      state.selectedStyleIds = [];
      state.multiStyleEnabled = false;
      elements.postMultiStylePanel?.classList.add('hidden');
      if (elements.postEnableMultiStyle) {
        elements.postEnableMultiStyle.checked = false;
      }
      if (elements.postMultiStyleList) {
        elements.postMultiStyleList.innerHTML = '';
      }
    }

    updateReviewButtonState();
  }

  function resolveAutoMatchedSubstyle(pack) {
    if (!pack || !Array.isArray(pack.substyles) || pack.substyles.length === 0) return null;

    const packDefault = pack.substyles.find((style) => style.is_pack_default);
    if (packDefault && !String(state.photoContext?.genre || '').trim()) return packDefault;

    const contextGenre = String(state.photoContext?.genre || '').toLowerCase();
    if (contextGenre) {
      const exact = pack.substyles.find((style) => String(style.genre || '').toLowerCase() === contextGenre);
      if (exact) return exact;
    }

    return [...pack.substyles].sort((a, b) => Number(b.confidence || 0) - Number(a.confidence || 0))[0] || pack.substyles[0];
  }

  function selectPostPack(packId) {
    const nextPackId = packId || null;
    const packChanged = nextPackId !== state.selectedPackId;
    state.selectedPackId = nextPackId;
    if (packChanged) {
      state.selectedStyleId = null;
      state.selectedStyleIds = [];
      state.multiStyleEnabled = false;
    }
    renderPostPackSelectors();

    const reviewBtn = document.getElementById('goto-step-3');
    const summaryPanel = document.getElementById('post-pack-summary');

    if (state.selectedPackId) {
      const pack = state.packs.find((candidate) => candidate.id === state.selectedPackId);
      const autoStyle = resolveAutoMatchedSubstyle(pack);
      if (reviewBtn) reviewBtn.disabled = !autoStyle;
      if (summaryPanel && pack) {
        summaryPanel.classList.remove('hidden');
        updatePostPackSummary();
      }
    } else {
      if (reviewBtn) reviewBtn.disabled = true;
      if (summaryPanel) summaryPanel.classList.add('hidden');
    }
  }

  function selectPostSubstyle(styleId) {
    if (styleId) {
      const style = state.availableStyles.find((candidate) => candidate.id === styleId);
      if (style) {
        useStyle(style);
        if (state.multiStyleEnabled) {
          state.selectedStyleIds = [styleId, ...state.selectedStyleIds.filter((id) => id !== styleId)];
        }
      }
    } else {
      state.selectedStyleId = null;
    }
    renderPostPackSelectors();
    updateReviewButtonState();
    updatePostPackSummary();
  }

  function handlePostMultiStyleToggle(event) {
    state.multiStyleEnabled = Boolean(event.target.checked);

    const pack = state.packs.find((candidate) => candidate.id === state.selectedPackId);
    if (state.multiStyleEnabled && pack) {
      syncMultiStyleSelection(pack, { seedIfEmpty: true });
    }

    renderPostPackSelectors();
    updateReviewButtonState();
    updatePostPackSummary();
  }

  function handlePostMultiStylePick(event) {
    const styleId = event.target.value;
    if (!styleId) return;

    if (event.target.checked) {
      state.selectedStyleIds = [...new Set([...state.selectedStyleIds, styleId])];
      if (!state.selectedStyleId) {
        state.selectedStyleId = styleId;
      }
    } else {
      state.selectedStyleIds = state.selectedStyleIds.filter((id) => id !== styleId);
      if (state.selectedStyleId === styleId) {
        state.selectedStyleId = state.selectedStyleIds[0] || null;
      }
    }

    renderPostPackSelectors();
    updateReviewButtonState();
    updatePostPackSummary();
  }

  function updatePostPackSummary() {
    const summaryPanel = document.getElementById('post-pack-summary');
    if (!summaryPanel || !state.selectedPackId) return;

    const pack = state.packs.find((candidate) => candidate.id === state.selectedPackId);
    if (!pack) {
      summaryPanel.classList.add('hidden');
      return;
    }

    const effectiveStyle = getEffectivePostStyle();
    const selectedStyles = getSelectedPostStyles(pack);
    const totalPhotos = pack.substyles.reduce((sum, substyle) => sum + (substyle.training_info?.photo_count || 0), 0);

    summaryPanel.classList.remove('hidden');
    document.getElementById('summary-genre').textContent = displayGenre(effectiveStyle?.genre || pack.substyles[0]?.genre || t('packs.mixed'));
    document.getElementById('summary-confidence').textContent = state.multiStyleEnabled
      ? t('packs.stylesSelected', { count: selectedStyles.length, plural: selectedStyles.length === 1 ? '' : 's' })
      : effectiveStyle
        ? t('packs.confidence', { value: Math.round(Number(effectiveStyle.confidence || 0)) })
        : t('packs.ready');
    document.getElementById('summary-mask').textContent = effectiveStyle?.mask_behavior
      ? String(effectiveStyle.mask_behavior).replace(/([a-z])([A-Z])/g, '$1 $2')
      : t('packs.adaptiveSubjectSky');
    document.getElementById('summary-desc').textContent = state.multiStyleEnabled
      ? t('packs.multiStyleSummary', { style: effectiveStyle?.name || selectedStyles[0]?.name || t('post.autoMatch'), count: selectedStyles.length, plural: selectedStyles.length === 1 ? '' : 's' })
      : effectiveStyle
        ? t('packs.autoMatchSummary', { style: effectiveStyle.name, count: effectiveStyle.training_info?.photo_count || 0, preview: '' })
        : t('packs.trainedRawSummary', { count: totalPhotos, substyles: pack.substyles.length });
  }

  function syncMultiStyleSelection(pack, { seedIfEmpty = false } = {}) {
    if (!pack?.substyles?.length) {
      state.selectedStyleIds = [];
      return;
    }

    const validIds = new Set(pack.substyles.map((style) => style.id));
    state.selectedStyleIds = state.selectedStyleIds.filter((id) => validIds.has(id));

    if (seedIfEmpty && state.selectedStyleIds.length === 0) {
      const autoStyle = resolveAutoMatchedSubstyle(pack);
      const seedStyleId = state.selectedStyleId || autoStyle?.id || pack.substyles[0]?.id || null;
      if (seedStyleId) {
        state.selectedStyleIds = [seedStyleId];
      }
    }

    if (state.selectedStyleId && validIds.has(state.selectedStyleId) && state.selectedStyleIds.includes(state.selectedStyleId)) {
      state.selectedStyleIds = [state.selectedStyleId, ...state.selectedStyleIds.filter((id) => id !== state.selectedStyleId)];
    }
  }

  function getSelectedPostStyles(pack) {
    if (!pack?.substyles?.length) return [];
    if (!state.multiStyleEnabled) {
      const effectiveStyle = getEffectivePostStyle();
      return effectiveStyle ? [effectiveStyle] : [];
    }
    syncMultiStyleSelection(pack, { seedIfEmpty: true });
    return state.selectedStyleIds
      .map((styleId) => pack.substyles.find((style) => style.id === styleId))
      .filter(Boolean);
  }

  function updateReviewButtonState() {
    const reviewBtn = document.getElementById('goto-step-3');
    if (!reviewBtn) return;

    const pack = state.packs.find((candidate) => candidate.id === state.selectedPackId);
    const autoStyle = resolveAutoMatchedSubstyle(pack);
    reviewBtn.disabled = state.multiStyleEnabled
      ? state.selectedStyleIds.length === 0
      : !state.selectedStyleId && !autoStyle;
  }

  return {
    ensurePrimarySelections,
    loadStyles,
    renderPostPackSelectors,
    resolveAutoMatchedSubstyle,
    updatePostPackSummary
  };
}

function getStyleCoverPath(style) {
  const persisted = style?.preview_image_path;
  if (isCoverImagePath(persisted)) return persisted;

  const local = state.styleCovers?.[style?.id];
  return isCoverImagePath(local) ? local : null;
}

function getEffectivePostStyle() {
  if (state.selectedStyleId) {
    return state.availableStyles.find((style) => style.id === state.selectedStyleId) || null;
  }
  if (state.multiStyleEnabled && state.selectedStyleIds.length > 0) {
    return state.availableStyles.find((style) => style.id === state.selectedStyleIds[0]) || null;
  }
  if (!state.selectedPackId) {
    return null;
  }
  const pack = state.packs.find((candidate) => candidate.id === state.selectedPackId);
  if (!pack || !Array.isArray(pack.substyles) || pack.substyles.length === 0) return null;
  const contextGenre = String(state.photoContext?.genre || '').toLowerCase();
  const packDefault = pack.substyles.find((style) => style.is_pack_default);
  if (packDefault && !contextGenre) return packDefault;
  if (contextGenre) {
    const exact = pack.substyles.find((style) => String(style.genre || '').toLowerCase() === contextGenre);
    if (exact) return exact;
  }
  return [...pack.substyles].sort((a, b) => Number(b.confidence || 0) - Number(a.confidence || 0))[0] || pack.substyles[0];
}
