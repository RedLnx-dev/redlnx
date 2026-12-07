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
import { state, TRAINING_SETUP_STEP_IDS } from '../../core/state.js';
import { invoke } from '../../core/tauri.js';
import { createTrainingPlanReview } from './plan.js';
import { libraryPlanRow } from './setup.helpers.js';

export function createTrainingSetupController() {
  const trainingPlanReview = createTrainingPlanReview({
    elements,
    state,
    invoke,
    getSelectedRows: getSelectedTrainingRows,
    validateTrainingForm
  });

  function setTrainingSetupHidden(hidden) {
    TRAINING_SETUP_STEP_IDS.forEach((stepId) => {
      document.getElementById(stepId)?.classList.toggle('hidden', hidden);
    });
  }

  function getSelectedTrainingRows() {
    const selected = new Set(state.selectedLrcatAdvancedBatchIds || []);
    return (state.lrcatAdvancedSuggestions || []).filter((row) => selected.has(row.id));
  }

  // The Library plan rows are the one object renaming a substyle, confirming a
  // genre and starting the run all read. The run itself only ever sends back
  // the stable source ref: the curation is indexed in the catalog and is
  // resolved there, not in JS.
  function prepareLibraryTrainingPlan(sources) {
    const rows = (Array.isArray(sources) ? sources : [])
      .filter((source) => source?.id && Number(source.eligible || 0) > 0)
      .map(libraryPlanRow);
    state.lrcatAdvancedSuggestions = rows;
    state.selectedLrcatAdvancedBatchIds = rows.map((row) => row.id);
    trainingPlanReview.reset();
    trainingPlanReview.render({ loadPreviews: true });
    validateTrainingForm();
  }

  // Single echo seam for the Svelte Train island: every setup mutation ends
  // here, so one dispatch notifies the island to re-read the canonical state.
  // The island never writes state; it asks via CustomEvents.
  function validateTrainingForm() {
    window.dispatchEvent(new CustomEvent('redlnx:train-data'));
  }

  // Compose-step setters for the Svelte island: write the same DOM inputs that
  // startTraining reads at click-time.
  function setTrainStyleName(name) {
    if (elements.trainStyleName) elements.trainStyleName.value = name || '';
    validateTrainingForm();
  }

  function setTrainDeepProfile(enabled) {
    if (elements.trainDeepProfile) elements.trainDeepProfile.checked = Boolean(enabled);
  }

  return {
    setTrainStyleName,
    setTrainDeepProfile,
    setTrainingSubstyleName: trainingPlanReview.setSubstyleName,
    confirmTrainingGenre: trainingPlanReview.confirmGenre,
    setTrainingRowGenre: trainingPlanReview.setRowGenre,
    getSelectedTrainingRows,
    prepareLibraryTrainingPlan,
    setTrainingSetupHidden,
    validateTrainingForm
  };
}
