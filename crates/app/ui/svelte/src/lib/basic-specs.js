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

// The Basic lever specs, one copy for every surface that drives these levers
// (BasicPanel, the hold-to-edit HUD, Styles edit, mask adjustments).

import { wbAsShotSeed } from './wb-presets.js';

export const BASIC_SPECS = [
  {
    field: 'temperature',
    labelKey: 'manualEdit.basic.temperature',
    min: 2000,
    max: 50000,
    mapping: 'log',
    defaultValue: 5500,
    asShotField: 'asShotTemperature',
    asShotSeed: wbAsShotSeed,
    suffix: 'K',
    trackClass: 'me-temperature-gradient',
    format: (v) => `${Number(v).toFixed(0)}`,
  },
  {
    field: 'tint',
    labelKey: 'manualEdit.basic.tint',
    min: -150,
    max: 150,
    step: 1,
    defaultValue: 0,
    asShotField: 'asShotTint',
    asShotSeed: wbAsShotSeed,
    asShotSentinelField: 'temperature',
    asShotAllowZero: true,
    trackClass: 'me-tint-gradient',
  },
  {
    field: 'exposure',
    labelKey: 'manualEdit.basic.exposure',
    min: -5,
    max: 5,
    step: 0.01,
    defaultValue: 0,
    float: true,
    suffix: ' EV',
    rangeRamp: 'var(--tone-zone-track)',
    trackBold: true,
  },
  { field: 'contrast', labelKey: 'manualEdit.basic.contrast', min: -100, max: 100, step: 1, defaultValue: 0 },
  { field: 'highlights', labelKey: 'manualEdit.basic.highlights', min: -100, max: 100, step: 1, defaultValue: 0 },
  { field: 'shadows', labelKey: 'manualEdit.basic.shadows', min: -100, max: 100, step: 1, defaultValue: 0 },
  { field: 'whites', labelKey: 'manualEdit.basic.whites', min: -100, max: 100, step: 1, defaultValue: 0 },
  { field: 'blacks', labelKey: 'manualEdit.basic.blacks', min: -100, max: 100, step: 1, defaultValue: 0 },
];

export const COLOR_SPECS = [
  { field: 'vibrance', labelKey: 'manualEdit.basic.vibrance', min: -100, max: 100, step: 1, defaultValue: 0, trackClass: 'me-saturation-gradient' },
  { field: 'saturation', labelKey: 'manualEdit.basic.saturation', min: -100, max: 100, step: 1, defaultValue: 0, trackClass: 'me-saturation-gradient' },
  { field: 'chroma_contrast', labelKey: 'manualEdit.basic.chromaContrast', min: -100, max: 100, step: 1, defaultValue: 0, trackClass: 'me-chroma-contrast-gradient' },
];

export function basicSpec(field) {
  return [...BASIC_SPECS, ...COLOR_SPECS].find((spec) => spec.field === field) ?? null;
}
