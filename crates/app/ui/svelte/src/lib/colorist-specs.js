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

// Shared Colorist slider specs and helpers used by Classic HSL and Smart Color.

import { GRADING_WHEELS } from './color-grading.js';

export const COLOR_SWATCHES = {
  red: 'var(--slider-swatch-red)',
  orange: 'var(--slider-swatch-orange)',
  yellow: 'var(--slider-swatch-yellow)',
  green: 'var(--slider-swatch-green)',
  aqua: 'var(--slider-swatch-aqua)',
  blue: 'var(--slider-swatch-blue)',
  purple: 'var(--slider-swatch-purple)',
  magenta: 'var(--slider-swatch-magenta)',
};

export const COLORIST_RANGE = 60;

export const COLORIST_COLORS = [
  ['red', 'red'],
  ['yellow', 'yellow'],
  ['green', 'green'],
  ['cyan', 'aqua'],
  ['blue', 'blue'],
  ['magenta', 'magenta'],
];

export const COLORIST_KEYS = COLORIST_COLORS.map(([color]) => color);

// A field a develop leaves out reads as its default.
export const readAt = (path, fallback) => (state) =>
  path.split('.').reduce((node, key) => node?.[key], state?.adjustments) ?? fallback;

// An edit made in a mode the photo does not store yet stores that mode with it, as one change.
export const commitIn = (mode, path) => (value, store, meta = null) => {
  const entries = [[path, value]];
  if ((store.getState().adjustments?.colour_mode ?? 'Classic') !== mode) entries.push(['colour_mode', mode]);
  store.setAdjustmentsPaths(entries, path, meta);
};

// Every value zero, a Colorist range at its default; a set left out is at its default.
export const colourSetAtDefault = (node) =>
  node == null ||
  (typeof node === 'object'
    ? Object.entries(node).every(([key, value]) => (key === 'range' ? value === COLORIST_RANGE : colourSetAtDefault(value)))
    : !node);

// True when Colorist moves any pixel: matches `ColoristSettings::is_identity`
// in Rust (ranges and skin guard only shape an active move).
export function coloristHasMoves(colorist) {
  if (!colorist) return false;
  if (colorist.saturation || colorist.depth) return true;
  return COLORIST_KEYS.some((key) => {
    const colour = colorist[key];
    return Boolean(colour && (colour.hue || colour.saturation || colour.density));
  });
}

// True when either Colorist or non-toned Color Grading moves pixels, so Skin
// guard has an active edit to modulate.
export function hasSkinGuardTarget(adjustments) {
  if (!adjustments) return false;
  if (coloristHasMoves(adjustments.colorist)) return true;
  if (adjustments.convert_to_grayscale && adjustments.colorize_grayscale) return false;
  return GRADING_WHEELS.some(({ region }) => {
    const wheel = adjustments[region];
    return Boolean(wheel && (wheel.saturation || wheel.luminance));
  });
}

const coloristSpec = (path, labelKey, min, max, extra = {}) => ({
  path,
  read: readAt(path, extra.defaultValue ?? 0),
  commit: commitIn('Colorist', path),
  labelKey,
  min,
  max,
  step: 1,
  defaultValue: 0,
  float: true,
  ...extra,
});

export const COLORIST_GROUPS = COLORIST_COLORS.map(([color, swatch]) => ({
  key: color,
  swatch: COLOR_SWATCHES[swatch],
  specs: [
    coloristSpec(`colorist.${color}.hue`, 'manualEdit.hsl.tab.hue', -60, 60, {
      step: 0.1,
      suffix: '°',
      chromatic: true,
      rangeRamp: `var(--hsl-track-hue-${swatch})`,
    }),
    coloristSpec(`colorist.${color}.saturation`, 'manualEdit.hsl.tab.saturation', -100, 100, {
      suffix: '%',
      chromatic: true,
      rangeRamp: `var(--hsl-track-saturation-${swatch})`,
    }),
    coloristSpec(`colorist.${color}.density`, 'manualEdit.colorist.density', -100, 100, { suffix: '%' }),
    coloristSpec(`colorist.${color}.range`, 'manualEdit.colorist.range', 5, 180, {
      defaultValue: COLORIST_RANGE,
      suffix: '°',
    }),
  ],
}));

export const COLORIST_PURITY = coloristSpec('colorist.saturation', 'manualEdit.colorist.purity', -100, 100, {
  suffix: '%',
  chromatic: true,
  rangeRamp: 'var(--saturation-track)',
});

export const COLORIST_DEPTH = coloristSpec('colorist.depth', 'manualEdit.colorist.depth', 0, 100, {
  suffix: '%',
  rangeRamp: 'var(--colorist-depth-track)',
});
