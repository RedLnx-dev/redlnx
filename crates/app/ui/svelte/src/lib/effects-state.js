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

// Whether an effect touches the pixels: it may hold a value while disabled,
// or be enabled at a neutral amount. `acts()` mirrors the early-return guard of
// `crates/render/src/operators/effect/*.rs` (fn apply); nothing ties them, so
// change both together.

export const OFF = 'off';
export const IDLE = 'idle';
export const ACTIVE = 'active';

// The switch label for each state, shared by every panel that uses it.
export const STATE_LABEL = {
  off: 'manualEdit.effects.stateOff',
  idle: 'manualEdit.effects.stateIdle',
  active: 'manualEdit.effects.stateOn',
};

const ACTS = {
  post_crop_vignette: (e) => Math.abs(num(e.amount)) >= 0.5,
  grain: (e) => num(e.amount) > 0,
  soften: (e) => num(e.mix) > 0,
  bloom: (e) => num(e.strength) > 0,
  halation: (e) => num(e.strength) > 0,
  anamorphic: (e) => num(e.strength) > 0,
  pro_mist: (e) => num(e.strength) > 0,
  dark_orton: (e) => num(e.strength) > 0,
  crisp: (e) => num(e.strength) > 0,
  bleach_bypass: (e) => num(e.strength) > 0,
  colorize: (e) => num(e.strength) > 0,
  split_toning: (e) => num(e.strength) > 0
    && (num(e.shadows_saturation) > 0 || num(e.highlights_saturation) > 0),
  light_wrap: (e, a) => num(e.strength) > 0 && !!e.mask_id
    && (a?.masks ?? []).some((mask) => Object.values(mask)[0]?.id === e.mask_id),
};

// `ColorizeSettings::default()`: the sepia "Toned" starts from when the photo
// has no tint yet.
export const COLORIZE_DEFAULT = { hue: 35, saturation: 25, strength: 100 };

// Values an effect carried while off in photos saved under older defaults;
// switching it on starts from the current defaults instead.
const LEGACY_PARKED = {
  soften: [
    { size: 50, saturation: 100, brightness: 0.33, mix: 50 },
    { size: 50, saturation: 88, brightness: 0.25, mix: 50 },
  ],
  bloom: [
    { size: 3, threshold: 70, strength: 25 },
    { size: 12, threshold: 75, strength: 25 },
  ],
  halation: [
    { size: 18, threshold: 75, strength: 14, warmth: 100 },
    { size: 18, threshold: 88, strength: 25, warmth: 100 },
  ],
  pro_mist: [
    { strength: 25, size: 30, veil: 25, blacks: 75, softness: 25, color: 100 },
    { strength: 40, size: 64, threshold: 62, veil: 50, blacks: 40, softness: 50, color: 100 },
  ],
  dark_orton: [
    { strength: 35, size: 40, density: 50, highlights: 80, saturation: 85 },
    { strength: 40, size: 40, density: 0, highlights: 80, saturation: 100 },
  ],
  light_wrap: [
    { strength: 30, size: 20 },
  ],
};

export function parkedOnLegacy(adjustments, key) {
  const legacies = LEGACY_PARKED[key];
  const settings = adjustments?.[key];
  if (!legacies || !settings) return false;
  return legacies.some((legacy) =>
    Object.entries(legacy).every(([field, value]) => Math.abs(num(settings[field]) - value) < 1e-3),
  );
}

function num(value) {
  const n = Number(value);
  return Number.isFinite(n) ? n : 0;
}

export function effectState(adjustments, key) {
  const settings = adjustments?.[key];
  if (!settings?.enabled) return OFF;
  const acts = ACTS[key];
  return acts?.(settings, adjustments) ? ACTIVE : IDLE;
}

export const EFFECT_KEYS = Object.freeze(Object.keys(ACTS));

export function activeEffectCount(adjustments) {
  if (!adjustments) return 0;
  let count = 0;
  for (const key of EFFECT_KEYS) {
    if (effectState(adjustments, key) !== OFF) count += 1;
  }
  const zones = adjustments.tonal_zones?.zones ?? [];
  if (zones.some((zone) => num(zone.chroma) !== 0)) count += 1;
  return count;
}
