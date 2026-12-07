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

import { GLIDE } from './glide-meta.js';

export const WB_PRESET_AS_SHOT = 'asShot';
export const WB_PRESET_CUSTOM = 'custom';

const WB_PRESETS = [
  { key: 'daylight', temperature: 5500, tint: 10 },
  { key: 'cloudy', temperature: 6500, tint: 10 },
  { key: 'shade', temperature: 7500, tint: 10 },
  { key: 'tungsten', temperature: 2850, tint: 0 },
  { key: 'fluorescent', temperature: 3800, tint: 21 },
  { key: 'flash', temperature: 5500, tint: 0 },
];

export function wbPresetOptions() {
  return [WB_PRESET_AS_SHOT, ...WB_PRESETS.map((p) => p.key), WB_PRESET_CUSTOM];
}

export function matchWbPreset(temperature, tint) {
  const temp = Number(temperature);
  const ti = Number(tint) || 0;
  if (!(temp > 0) && ti === 0) return WB_PRESET_AS_SHOT;
  const hit = WB_PRESETS.find((p) => p.temperature === temp && p.tint === ti);
  return hit ? hit.key : WB_PRESET_CUSTOM;
}

const WB_AS_SHOT_TWIN = {
  temperature: { field: 'tint', asShot: 'asShotTint', allowZero: true },
  tint: { field: 'temperature', asShot: 'asShotTemperature', allowZero: false },
};

export function wbAsShotSeed(state, field) {
  const twin = WB_AS_SHOT_TWIN[field];
  if (!twin) return null;
  const adjustments = state?.adjustments;
  if (!adjustments) return null;
  if (matchWbPreset(adjustments.temperature, adjustments.tint) !== WB_PRESET_AS_SHOT) return null;
  const measured = Number(state[twin.asShot]);
  if (!Number.isFinite(measured)) return null;
  if (measured <= 0 && !twin.allowZero) return null;
  return { [twin.field]: Math.round(measured) };
}

export function applyWbPreset(manualEdit, key) {
  if (key === WB_PRESET_CUSTOM) return;
  const preset =
    key === WB_PRESET_AS_SHOT
      ? { temperature: 0, tint: 0 }
      : WB_PRESETS.find((p) => p.key === key);
  if (!preset) return;
  manualEdit.setAdjustmentsPaths(
    [
      ['temperature', preset.temperature],
      ['tint', preset.tint],
    ],
    'white_balance',
    GLIDE,
  );
}
