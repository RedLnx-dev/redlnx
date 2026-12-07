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

export const ONBOARDING_PHOTOS = Object.freeze({
  edited: './assets/onboarding/calascio-edited.webp',
  base: './assets/onboarding/calascio-base.webp',
});

export const IDENTITY_PATHS = [
  {
    id: 'import',
    titleKey: 'wizard.pathImportTitle',
    bodyKey: 'wizard.pathImportBody',
    noteKeys: ['wizard.pathImportNote'],
    photo: { src: ONBOARDING_PHOTOS.edited, overlay: '.xmp' },
  },
  {
    id: 'fresh',
    titleKey: 'wizard.pathFreshTitle',
    bodyKey: 'wizard.pathFreshBody',
    noteKeys: ['wizard.pathFreshNote'],
    photo: { src: ONBOARDING_PHOTOS.edited, base: ONBOARDING_PHOTOS.base },
  },
];

export const TASTE_QUESTIONS = [
  {
    id: 'tone',
    titleKey: 'wizard.tasteToneTitle',
    choices: [
      { id: 'open', titleKey: 'wizard.tasteToneOpen', bodyKey: 'wizard.tasteToneOpenBody' },
      { id: 'deep', titleKey: 'wizard.tasteToneDeep', bodyKey: 'wizard.tasteToneDeepBody' },
    ],
    values: {
      open: { highlightRecovery: 4, shadowLift: 4, contrast: 2, mood: 2 },
      deep: { highlightRecovery: 2, shadowLift: 2, contrast: 4, mood: 4 },
    },
  },
  {
    id: 'temperature',
    titleKey: 'wizard.tasteTemperatureTitle',
    choices: [
      { id: 'cool', titleKey: 'wizard.tasteCool', bodyKey: 'wizard.tasteCoolBody' },
      { id: 'warm', titleKey: 'wizard.tasteWarm', bodyKey: 'wizard.tasteWarmBody' },
    ],
    values: {
      cool: { whiteBalanceBias: 2, skinToneWarmth: 2 },
      warm: { whiteBalanceBias: 4, skinToneWarmth: 4 },
    },
  },
  {
    id: 'colour',
    titleKey: 'wizard.tasteColourTitle',
    choices: [
      { id: 'quiet', titleKey: 'wizard.tasteColourQuiet', bodyKey: 'wizard.tasteColourQuietBody' },
      { id: 'vivid', titleKey: 'wizard.tasteColourVivid', bodyKey: 'wizard.tasteColourVividBody' },
    ],
    values: { quiet: { saturationTaste: 2 }, vivid: { saturationTaste: 4 } },
  },
  {
    id: 'texture',
    titleKey: 'wizard.tasteTextureTitle',
    choices: [
      { id: 'soft', titleKey: 'wizard.tasteTextureSoft', bodyKey: 'wizard.tasteTextureSoftBody' },
      { id: 'crisp', titleKey: 'wizard.tasteTextureCrisp', bodyKey: 'wizard.tasteTextureCrispBody' },
    ],
    values: { soft: { clarity: 2 }, crisp: { clarity: 4 } },
  },
  {
    id: 'intensity',
    titleKey: 'wizard.tasteIntensityTitle',
    choices: [
      { id: 'natural', titleKey: 'wizard.tasteIntensityNatural', bodyKey: 'wizard.tasteIntensityNaturalBody' },
      { id: 'pushed', titleKey: 'wizard.tasteIntensityPushed', bodyKey: 'wizard.tasteIntensityPushedBody' },
    ],
    values: { natural: { intensity: 2 }, pushed: { intensity: 4 } },
  },
];

export const DEFAULT_INGEST_CONSENTS = Object.freeze({
  embedding: true,
  semantic: true,
  faces: false,
});

export function normalizeOnboardingProfile(profile) {
  const onboarding = profile?.onboarding || {};
  const validPath = IDENTITY_PATHS.some((option) => option.id === onboarding.identityPath)
    ? onboarding.identityPath
    : '';
  return {
    ...profile,
    onboarding: {
      identityPath: validPath,
      ingestConsents: {
        ...DEFAULT_INGEST_CONSENTS,
        ...(onboarding.ingestConsents || {}),
      },
    },
  };
}

export const TASTE_COUNTS = [5, 10, 15];

// Photo i judges axis i % 5, so every axis gets count / 5 answers.
export function tasteQuestionAt(index) {
  return TASTE_QUESTIONS[index % TASTE_QUESTIONS.length];
}

// Edited pairs per axis (`<axis>-<n>-<choice>.webp`): each round on an axis
// shows its next pair, cycling when an axis has fewer pairs than rounds.
const TASTE_PAIRS = { tone: 3, temperature: 3, colour: 3, texture: 3, intensity: 3 };

export function tastePhotoAt(index, choiceId) {
  const axis = tasteQuestionAt(index).id;
  const pairs = TASTE_PAIRS[axis];
  if (!pairs) return null;
  const pair = (Math.floor(index / TASTE_QUESTIONS.length) % pairs) + 1;
  return { src: `./assets/onboarding/taste/${axis}-${pair}-${choiceId}.webp` };
}

// Each answer pulls the axis fields by ±1 around the neutral 3. Consistent answers
// across more photos push towards 1 or 5; mixed answers stay near 3. A single
// answer per axis yields 2 or 4.
export function applyTasteAnswers(profile, answers) {
  const byQuestion = new Map();
  answers.forEach((choiceId, index) => {
    if (!choiceId) return;
    const question = tasteQuestionAt(index);
    const values = question.values[choiceId];
    if (!values) return;
    byQuestion.set(question.id, [...(byQuestion.get(question.id) || []), values]);
  });
  const updates = {};
  for (const votes of byQuestion.values()) {
    const strength = Math.min(2, 1 + (votes.length - 1) / 3);
    for (const field of Object.keys(votes[0])) {
      const offset = votes.reduce((sum, values) => sum + (values[field] - 3), 0) / votes.length;
      updates[field] = Math.max(1, Math.min(5, Math.round(3 + offset * strength)));
    }
  }
  return {
    ...profile,
    editingPreferences: {
      ...profile.editingPreferences,
      ...updates,
    },
  };
}
