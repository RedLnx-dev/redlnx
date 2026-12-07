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

import { loadPhotoPreviews, PreviewPurpose } from '../../shared/previews.js';
import { indexThumbnail } from '../../shared/thumbnails.js';
import { uniquePaths } from '../../shared/utils.js';

const TRAINING_PLAN_PREVIEW_COUNT = 4;
export const TRAINING_GENRE_CHOICES = [
  'General Photography',
  'Wedding Photography',
  'Concert & Live Music',
  'Portrait Photography',
  'Landscape Photography',
  'Street Photography',
  'Event Photography',
  'Sports Photography',
  'Macro Photography',
  'Food Photography',
  'Architecture Photography',
  'Astrophotography',
  'Wildlife Photography'
];

// The Library plan's canonical state: substyle names, genre confirmations and
// the sample thumbnails the Train island reads.
export function createTrainingPlanReview({
  elements,
  state,
  getSelectedRows,
  validateTrainingForm
}) {
  function render({ loadPreviews = false } = {}) {
    const rows = getSelectedRows();
    if (rows.length === 0) return;

    ensureSubstyleNames(rows);
    syncGenreConfirmationFlags(rows);
    prefillPackName(rows);

    if (loadPreviews) {
      void loadThumbnails(rows);
    }
  }

  function reset() {
    state.trainingSubstyleNames = {};
    state.trainingPlanThumbnails = {};
    state.trainingPlanThumbnailRequestId += 1;
    state.trainingGenreConfirmed = {};
  }

  async function loadThumbnails(rows) {
    const requestId = ++state.trainingPlanThumbnailRequestId;

    try {
      const photos = uniquePaths(rows
        .flatMap((row) => arrayValues(row.sample_paths).slice(0, TRAINING_PLAN_PREVIEW_COUNT))
        .filter(Boolean))
        .slice(0, 48);

      if (photos.length === 0) return;

      const thumbnails = await loadPhotoPreviews(photos, PreviewPurpose.Grid);
      if (requestId !== state.trainingPlanThumbnailRequestId) return;

      const map = { ...(state.trainingPlanThumbnails || {}) };
      for (const row of thumbnails || []) {
        if (row?.path && row?.url) {
          indexThumbnail(map, row.path, row.url);
        }
      }
      state.trainingPlanThumbnails = map;
      render();
    } catch (error) {
      console.warn('Training plan thumbnails failed:', error);
    } finally {
      if (requestId === state.trainingPlanThumbnailRequestId) {
        // Previews (and sample paths) are in canonical state now.
        window.dispatchEvent(new CustomEvent('redlnx:train-data'));
      }
    }
  }

  function ensureSubstyleNames(rows) {
    const next = { ...(state.trainingSubstyleNames || {}) };
    rows.forEach((row) => {
      if (!Object.prototype.hasOwnProperty.call(next, row.id)) {
        next[row.id] = defaultSubstyleName(row);
      }
    });
    state.trainingSubstyleNames = next;
  }

  function defaultSubstyleName(row) {
    return row.recommended_style_name || row.label || 'Substyle';
  }

  function prefillPackName(rows) {
    if (!elements.trainStyleName || elements.trainStyleName.value.trim()) return;

    elements.trainStyleName.value = rows.length === 1 ? (rows[0].label || 'Personal Pack') : `${rows.length} Substyle Pack`;
    validateTrainingForm();
  }

  function arrayValues(values) {
    return (Array.isArray(values) ? values : [])
      .map((value) => String(value || '').trim())
      .filter(Boolean);
  }

  /// Sync `row.genre_confirmed` from the map keyed by row id, so a
  /// confirmation survives the suggestion fetch rebuilding the row.
  function syncGenreConfirmationFlags(rows) {
    const confirmedMap = state.trainingGenreConfirmed || {};
    rows.forEach((row) => {
      row.genre_confirmed = Boolean(confirmedMap[row.id]);
    });
  }

  function markGenreConfirmed(row, confirmed) {
    row.genre_confirmed = Boolean(confirmed);
    const next = { ...(state.trainingGenreConfirmed || {}) };
    if (confirmed) {
      next[row.id] = true;
    } else {
      delete next[row.id];
    }
    state.trainingGenreConfirmed = next;
  }

  // Setters for the Svelte island (trainingSubstyleNames, trainingGenreConfirmed).
  function setSubstyleName(id, name) {
    if (!id) return;
    state.trainingSubstyleNames = {
      ...(state.trainingSubstyleNames || {}),
      [id]: name
    };
  }

  function confirmGenre(id) {
    const row = getSelectedRows().find((candidate) => candidate.id === id);
    if (!row) return;
    markGenreConfirmed(row, true);
    validateTrainingForm();
  }

  function setRowGenre(id, genre) {
    const row = getSelectedRows().find((candidate) => candidate.id === id);
    if (!row || !genre) return;
    row.suggested_genre = genre;
    markGenreConfirmed(row, true);
    validateTrainingForm();
  }

  return {
    render,
    reset,
    setSubstyleName,
    confirmGenre,
    setRowGenre
  };
}
