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

// The three weighted luma zones. Global is a fourth wheel, not a zone: applied
// at weight 1.0.
export const ZONE_WHEELS = Object.freeze([
  { region: 'shadows_tint', labelKey: 'manualEdit.colorGrading.shadows' },
  { region: 'midtones_tint', labelKey: 'manualEdit.colorGrading.midtones' },
  { region: 'highlights_tint', labelKey: 'manualEdit.colorGrading.highlights' },
]);

export const GRADING_WHEELS = Object.freeze([
  ...ZONE_WHEELS,
  { region: 'global_tint', labelKey: 'manualEdit.colorGrading.global' },
]);

// The three fields each wheel owns, and their engine ranges. Region name plus
// field name IS the adjustment path the backend reads.
const RANGES = Object.freeze({
  hue: [0, 360],
  saturation: [0, 100],
  luminance: [-100, 100],
});

// The luminance ring is a half circle (`stroke-dasharray: 50 50`, pathLength
// 100, rotated 90deg): screen angles 90 (-100) to 270 (+100) through the left.
// Outside that span there is no track and no value.
export const LUMA_ARC_START = 90;
export const LUMA_ARC_END = 270;

export function screenAngle(dx, dy) {
  const angle = (Math.atan2(dy, dx) * 180) / Math.PI;
  return angle < 0 ? angle + 360 : angle;
}

export function onLumaArc(dx, dy) {
  const angle = screenAngle(dx, dy);
  return angle >= LUMA_ARC_START && angle <= LUMA_ARC_END;
}

/// Luminance under the pointer, clamped to the arc ends. Gate with `onLumaArc`:
/// off the arc the two halves clamp to opposite ends, a 200-unit jump.
export function pointerLuminance(dx, dy) {
  const span = LUMA_ARC_END - LUMA_ARC_START;
  const angle = Math.max(LUMA_ARC_START, Math.min(LUMA_ARC_END, screenAngle(dx, dy)));
  return ((angle - LUMA_ARC_START) / span) * 200 - 100;
}

export function luminanceAngle(value) {
  const span = LUMA_ARC_END - LUMA_ARC_START;
  return LUMA_ARC_START + ((value + 100) / 200) * span;
}

export function clampGradingValue(field, value) {
  const [min, max] = RANGES[field];
  return Math.max(min, Math.min(max, Math.round(Number(value))));
}

export function resetColorGrading(adjustments) {
  const next = { ...adjustments };
  for (const { region } of GRADING_WHEELS) {
    next[region] = {
      ...adjustments?.[region],
      hue: 0,
      saturation: 0,
      luminance: 0,
    };
  }
  next.color_grading_blending = 0;
  next.split_toning_balance = 0;
  return next;
}

// Oklab hue of `wheel_hue_to_oklab_deg` (render/operators/colour/
// color_grading.rs) at wheel angles 0, 15, ... 360. C 0.122 is the largest
// chroma inside sRGB for every hue at L 0.72.
export const WHEEL_OKLCH_HUES = Object.freeze([
  29.2, 34.5, 52.8, 84.2, 109.8, 125.8, 135.9, 141, 142.5, 144.4, 151.1, 166.6, 194.8,
  231.5, 256.2, 263.8, 264.1, 273.8, 293.8, 313, 328.4, 343.7, 2.6, 20.9, 29.2,
]);
export const WHEEL_L = 0.72;
export const WHEEL_C = 0.122;

/// The same hues left to right, wheel angle 0 to 360: a slider track.
export function wheelHueRamp() {
  const last = WHEEL_OKLCH_HUES.length - 1;
  const stops = WHEEL_OKLCH_HUES.map(
    (hue, index) => `oklch(${WHEEL_L} ${WHEEL_C} ${hue}) ${((index / last) * 100).toFixed(2)}%`,
  );
  return `linear-gradient(90deg in oklch, ${stops.join(', ')})`;
}

/// Neutral to the wheel's colour at `angle`: what a saturation amount adds.
export function wheelSaturationRamp(angle) {
  const step = 360 / (WHEEL_OKLCH_HUES.length - 1);
  const position = ((((Number(angle) || 0) % 360) + 360) % 360) / step;
  const index = Math.floor(position);
  const from = WHEEL_OKLCH_HUES[index];
  const to = WHEEL_OKLCH_HUES[index + 1];
  const delta = ((to - from + 540) % 360) - 180;
  const hue = (from + delta * (position - index) + 360) % 360;
  return `linear-gradient(90deg in oklch, oklch(${WHEEL_L} 0 ${hue.toFixed(1)}), oklch(${WHEEL_L} ${WHEEL_C} ${hue.toFixed(1)}))`;
}
