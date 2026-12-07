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

// The user profile the onboarding fills: its empty shape and the merge of a
// saved one, which keeps the keys the file on disk lacks.

export function createEmptyWizardState() {
  return {
    step: 0,
    profile: {
      schemaVersion: 1,
      wizardCompleted: false,
      wizardSkipped: false,
      genres: [],
      workload: {
        photosPerSession: null,
        minutesPerSession: null,
        sessionsPerWeek: 1
      },
      editingPreferences: {
        highlightRecovery: 3,
        shadowLift: 3,
        saturationTaste: 3,
        skinToneWarmth: 3,
        contrast: 3,
        whiteBalanceBias: 3,
        mood: 3,
        clarity: 3,
        maskUsage: 3,
        intensity: 3
      },
      liberationCounters: {
        photosProcessedTotal: 0,
        redlnxProcessingSeconds: 0,
        firstProcessedAt: null,
        lastProcessedAt: null
      }
    },
    profilePath: ''
  };
}

export function mergeSavedProfile(target, saved) {
  if (Array.isArray(saved.genres)) target.genres = saved.genres.slice();
  if (saved.workload && typeof saved.workload === 'object') {
    target.workload = {
      ...target.workload,
      ...saved.workload,
      photosPerSession: numberOr(saved.workload.photosPerSession, target.workload.photosPerSession),
      minutesPerSession: numberOr(saved.workload.minutesPerSession, target.workload.minutesPerSession),
      sessionsPerWeek: numberOr(saved.workload.sessionsPerWeek, target.workload.sessionsPerWeek)
    };
  }
  if (saved.editingPreferences && typeof saved.editingPreferences === 'object') {
    for (const key of Object.keys(target.editingPreferences)) {
      const incoming = saved.editingPreferences[key];
      if (incoming !== undefined && incoming !== null) {
        target.editingPreferences[key] = clampLikert(incoming);
      }
    }
  }
  if (saved.liberationCounters && typeof saved.liberationCounters === 'object') {
    target.liberationCounters = { ...target.liberationCounters, ...saved.liberationCounters };
  }
}

function numberOr(value, fallback) {
  const n = Number(value);
  return Number.isFinite(n) ? n : fallback;
}

function clampLikert(value) {
  const v = Math.round(Number(value));
  if (!Number.isFinite(v)) return 3;
  return Math.max(1, Math.min(5, v));
}
