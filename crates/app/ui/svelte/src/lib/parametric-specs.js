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

// The parametric tone curve's controls: its four regions and the three splits
// between them, as the editor (ParametricCurveView) and its sliders read them.
const ZONE_RAMP = 'var(--tone-zone-track)';

export const PARAMETRIC_SLIDERS = [
  { zone: 'highlights', path: 'tone_curve_settings.parametric.highlights', labelKey: 'manualEdit.toneCurve.highlights', min: -100, max: 100, step: 1, defaultValue: 0, rangeRamp: ZONE_RAMP },
  { zone: 'lights', path: 'tone_curve_settings.parametric.lights', labelKey: 'manualEdit.toneCurve.lights', min: -100, max: 100, step: 1, defaultValue: 0, rangeRamp: ZONE_RAMP },
  { zone: 'darks', path: 'tone_curve_settings.parametric.darks', labelKey: 'manualEdit.toneCurve.darks', min: -100, max: 100, step: 1, defaultValue: 0, rangeRamp: ZONE_RAMP },
  { zone: 'shadows', path: 'tone_curve_settings.parametric.shadows', labelKey: 'manualEdit.toneCurve.shadows', min: -100, max: 100, step: 1, defaultValue: 0, rangeRamp: ZONE_RAMP },
];

export const PARAMETRIC_SPLITS = [
  { path: 'tone_curve_settings.parametric.shadow_split', labelKey: 'manualEdit.toneCurve.shadowSplit', defaultValue: 25 },
  { path: 'tone_curve_settings.parametric.midtone_split', labelKey: 'manualEdit.toneCurve.midtoneSplit', defaultValue: 50 },
  { path: 'tone_curve_settings.parametric.highlight_split', labelKey: 'manualEdit.toneCurve.highlightSplit', defaultValue: 75 },
];
