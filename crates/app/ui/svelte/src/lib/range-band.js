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

// A Range mask's bands as the render reads them (`operators/masks_range.rs`):
// HSL hue and saturation, and Rec.2020 luma, on display-encoded sRGB, each a
// plateau with a smoothstep falloff. The Point Color controls draw and edit
// them through the adapters below: bars of four points per axis, and a
// hue-by-saturation field with a lightness strip.

import { clampNumber as clamp } from '../../shared/utils.js';

const LUMA = [0.2627, 0.678, 0.0593];
const FIELD = { width: 96, height: 45 };
const STRIP = 48;
const TRACK_STOPS = 24;

function smoothstep(t) {
  const x = clamp(t, 0, 1);
  return x * x * (3 - 2 * x);
}

function encode(c) {
  const x = clamp(c, 0, 1);
  return x <= 0.0031308 ? 12.92 * x : 1.055 * x ** (1 / 2.4) - 0.055;
}

/// Signed hue difference `a - b` in -180..180.
export function hueDelta(a, b) {
  return ((((a - b) % 360) + 540) % 360) - 180;
}

/// Hue (degrees), saturation and luma (0..100) of a scene-linear sample.
export function rangeCoordinates(linear) {
  return encodedCoordinates(linear.map(encode));
}

function encodedCoordinates([r, g, b]) {
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  const d = max - min;
  let h = 0;
  let s = 0;
  if (d >= 1e-6) {
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    h = max === r ? (g - b) / d + (g < b ? 6 : 0) : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    h /= 6;
  }
  return {
    hue: h * 360,
    saturation: s * 100,
    luma: clamp(LUMA[0] * r + LUMA[1] * g + LUMA[2] * b, 0, 1) * 100,
    srgb: [r, g, b].map((value) => Math.round(value * 255)),
  };
}

function softBand(x, lower, upper, feather) {
  const lo = Math.min(lower, upper);
  const hi = Math.max(lower, upper);
  if (x >= lo && x <= hi) return 1;
  if (feather <= 1e-6) return 0;
  return x < lo ? smoothstep((x - (lo - feather)) / feather) : smoothstep((hi + feather - x) / feather);
}

function hueWeight(hue, center, halfWidth, feather) {
  const distance = Math.abs(hueDelta(hue, center));
  const plateau = Math.max(0, halfWidth);
  if (distance <= plateau) return 1;
  if (distance >= plateau + feather) return 0;
  return smoothstep((plateau + feather - distance) / feather);
}

function hsl(h, s, l) {
  const hue = ((h % 360) + 360) % 360 / 360;
  const sat = clamp(s, 0, 100) / 100;
  const light = clamp(l, 0, 100) / 100;
  if (sat === 0) return [light, light, light].map((value) => Math.round(value * 255));
  const q = light < 0.5 ? light * (1 + sat) : light + sat - light * sat;
  const p = 2 * light - q;
  const channel = (t) => {
    const x = t < 0 ? t + 1 : t > 1 ? t - 1 : t;
    if (x < 1 / 6) return p + (q - p) * 6 * x;
    if (x < 1 / 2) return q;
    if (x < 2 / 3) return p + (q - p) * (2 / 3 - x) * 6;
    return p;
  };
  return [channel(hue + 1 / 3), channel(hue), channel(hue - 1 / 3)].map((value) => Math.round(value * 255));
}

/// The sample a band is drawn around: the picked colour, else the band's
/// own centre.
export function rangeOrigin(color, luminance) {
  const picked = Array.isArray(color?.sampled_color) ? color.sampled_color : null;
  const fromPick = picked && !(picked[0] === 128 && picked[1] === 128 && picked[2] === 128)
    ? encodedCoordinates(picked.map((value) => value / 255))
    : null;
  return {
    hue: fromPick?.hue ?? color?.hue_center ?? 0,
    saturation: fromPick?.saturation ?? ((color?.sat_min ?? 0) + (color?.sat_max ?? 100)) / 2,
    luma: fromPick?.luma ?? ((luminance?.min ?? 0) + (luminance?.max ?? 100)) / 2,
    srgb: picked ?? [128, 128, 128],
  };
}

/// The Point Color chart the bars and the field read, in the Range scales:
/// hue around the origin, saturation and luma 0..100.
export function rangeChart(color, luminance, origin) {
  const satCenter = ((color?.sat_min ?? 0) + (color?.sat_max ?? 100)) / 2;
  const lumCenter = luminance?.enabled ? ((luminance.min ?? 0) + (luminance.max ?? 100)) / 2 : origin.luma;
  const stops = (make) => Array.from({ length: TRACK_STOPS + 1 }, (_, index) => make(index / TRACK_STOPS));
  return {
    rangeScale: 1,
    hueSpan: 180,
    lch: [origin.luma, origin.saturation, origin.hue],
    chromaMax: 100,
    lightnessMax: 100,
    hueTrack: stops((t) => hsl(origin.hue - 180 + 360 * t, 85, 52)),
    chromaTrack: stops((t) => hsl(color?.hue_center ?? origin.hue, 100 * t, 50)),
    lightnessTrack: stops((t) => hsl(0, 0, 100 * t)),
    swatch: origin.srgb,
    edited: hsl(color?.hue_center ?? origin.hue, satCenter, clamp(lumCenter, 15, 85)),
    defaultBars: rangeBars({ ...defaultColor(), hue_center: origin.hue }, { min: 0, max: 100, feather: 10 }, origin),
  };
}

function defaultColor() {
  return { hue_center: 0, hue_width: 30, hue_feather: 10, sat_min: 0, sat_max: 100, sat_feather: 10 };
}

/// The bands as the bars' four points per axis, as offsets from the origin
/// (the bars add it back to place them).
export function rangeBars(color, luminance, origin) {
  const center = hueDelta(color?.hue_center ?? 0, origin.hue);
  const width = color?.hue_width ?? 30;
  const hueFeather = color?.hue_feather ?? 10;
  const band = (lower, upper, feather, from) => [lower - feather, lower, upper, upper + feather].map((value) => value - from);
  return {
    hue: [center - width - hueFeather, center - width, center + width, center + width + hueFeather],
    chroma: band(color?.sat_min ?? 0, color?.sat_max ?? 100, color?.sat_feather ?? 10, origin.saturation),
    lightness: luminance?.enabled
      ? band(luminance.min ?? 0, luminance.max ?? 100, luminance.feather ?? 10, origin.luma)
      : band(0, 100, luminance?.feather ?? 10, origin.luma),
  };
}

const round = (value) => Math.round(value * 10) / 10;

/// The side that moved sets a symmetric falloff: the bands have one feather.
function feather(points, previous) {
  const left = points[1] - points[0];
  const right = points[3] - points[2];
  return round(Math.max(0, Math.abs(left - previous) >= Math.abs(right - previous) ? left : right));
}

/// The band fields an edited axis of the bars writes.
export function barsToBand(axis, offsets, color, luminance, origin) {
  const from = axis === 'chroma' ? origin.saturation : axis === 'lightness' ? origin.luma : 0;
  const points = offsets.map((offset) => offset + from);
  if (axis === 'hue') {
    return { color_range: {
      ...color,
      hue_center: round((((origin.hue + (points[1] + points[2]) / 2) % 360) + 360) % 360),
      hue_width: round(Math.max(0, (points[2] - points[1]) / 2)),
      hue_feather: feather(points, color.hue_feather ?? 10),
    } };
  }
  if (axis === 'chroma') {
    return { color_range: {
      ...color,
      sat_min: round(clamp(points[1], 0, 100)),
      sat_max: round(clamp(points[2], 0, 100)),
      sat_feather: feather(points, color.sat_feather ?? 10),
    } };
  }
  return { luminance_range: {
    ...luminance,
    enabled: true,
    min: round(clamp(points[1], 0, 100)),
    max: round(clamp(points[2], 0, 100)),
    feather: feather(points, luminance.feather ?? 10),
  } };
}

/// The field (hue across, saturation up) and the lightness strip, each cell
/// weighted by the band it falls in.
export function rangePlanes(color, luminance, origin) {
  const field = { ...FIELD, rgb: new Uint8Array(FIELD.width * FIELD.height * 3), weight: new Uint8Array(FIELD.width * FIELD.height) };
  for (let y = 0; y < FIELD.height; y += 1) {
    const saturation = 100 * (1 - y / (FIELD.height - 1));
    for (let x = 0; x < FIELD.width; x += 1) {
      const hue = origin.hue - 180 + (360 * x) / (FIELD.width - 1);
      const index = y * FIELD.width + x;
      let weight = hueWeight(hue, color.hue_center ?? 0, color.hue_width ?? 30, color.hue_feather ?? 10) *
        softBand(saturation, color.sat_min ?? 0, color.sat_max ?? 100, color.sat_feather ?? 10);
      if (color.invert) weight = 1 - weight;
      field.rgb.set(hsl(hue, saturation, 50), index * 3);
      field.weight[index] = Math.round(weight * 255);
    }
  }
  const strip = { width: 1, height: STRIP, rgb: new Uint8Array(STRIP * 3), weight: new Uint8Array(STRIP) };
  for (let y = 0; y < STRIP; y += 1) {
    const luma = 100 * (1 - y / (STRIP - 1));
    let weight = luminance?.enabled ? softBand(luma, luminance.min ?? 0, luminance.max ?? 100, luminance.feather ?? 10) : 1;
    if (luminance?.enabled && luminance.invert) weight = 1 - weight;
    strip.rgb.set(hsl(0, 0, luma), y * 3);
    strip.weight[y] = Math.round(weight * 255);
  }
  return { field, strip };
}

/// The field's marker (hue shift, saturation scale, brightness scale) for the
/// band centres, as `PointColorField` reads a sample's adjustment.
export function rangeMarker(color, luminance, origin) {
  const satCenter = ((color.sat_min ?? 0) + (color.sat_max ?? 100)) / 2;
  const lumCenter = luminance?.enabled ? ((luminance.min ?? 0) + (luminance.max ?? 100)) / 2 : origin.luma;
  return {
    hue: hueDelta(color.hue_center ?? 0, origin.hue),
    saturation: origin.saturation > 1e-3 ? satCenter / origin.saturation : 1,
    brightness: origin.luma > 1e-4 ? (lumCenter / origin.luma) ** 3 : 1,
  };
}

/// A field or strip drag moves the band centres, keeping their widths.
export function markerToBand(patch, color, luminance, origin) {
  const next = {};
  if ('hue' in patch || 'saturation' in patch) {
    const satHalf = ((color.sat_max ?? 100) - (color.sat_min ?? 0)) / 2;
    const satCenter = 'saturation' in patch
      ? clamp(origin.saturation * patch.saturation, satHalf, 100 - satHalf)
      : ((color.sat_min ?? 0) + (color.sat_max ?? 100)) / 2;
    next.color_range = {
      ...color,
      ...('hue' in patch ? { hue_center: round((((origin.hue + patch.hue) % 360) + 360) % 360) } : {}),
      sat_min: round(satCenter - satHalf),
      sat_max: round(satCenter + satHalf),
    };
  }
  if ('brightness' in patch && origin.luma > 1e-4) {
    const half = luminance.enabled ? ((luminance.max ?? 100) - (luminance.min ?? 0)) / 2 : 15;
    const center = clamp(origin.luma * Math.cbrt(patch.brightness), half, 100 - half);
    next.luminance_range = { ...luminance, enabled: true, min: round(center - half), max: round(center + half) };
  }
  return next;
}

/// The bands a pick centres on the picked colour: the colour band's hue and
/// saturation, or the luminance band.
export function pickToBand(kind, linear, color, luminance) {
  const sample = rangeCoordinates(linear);
  if (kind === 'LuminanceRange') {
    const half = luminance.enabled && luminance.max - luminance.min < 100 ? (luminance.max - luminance.min) / 2 : 15;
    return { luminance_range: { ...luminance, enabled: true, min: round(clamp(sample.luma - half, 0, 100)), max: round(clamp(sample.luma + half, 0, 100)) } };
  }
  const satHalf = color.sat_max - color.sat_min < 100 ? (color.sat_max - color.sat_min) / 2 : 30;
  return { color_range: {
    ...color,
    enabled: true,
    sampled_color: sample.srgb,
    hue_center: round(sample.hue),
    sat_min: round(clamp(sample.saturation - satHalf, 0, 100)),
    sat_max: round(clamp(sample.saturation + satHalf, 0, 100)),
  } };
}
