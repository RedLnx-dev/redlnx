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

import { clampNumber as clamp } from '../../shared/utils.js';
import table from '../../../../../render/src/operators/curve/parametric_camera_raw.json';

const KNOTS = 65;

export function clampSplits(rawSplits) {
  const shadow = clamp(rawSplits[0] / 100, 0.02, 0.96);
  const midtone = clamp(rawSplits[1] / 100, shadow + 0.01, 0.98);
  const highlight = clamp(rawSplits[2] / 100, midtone + 0.01, 0.99);
  return [shadow, midtone, highlight];
}

export function zoneBands(rawSplits) {
  const [shadow, midtone, highlight] = clampSplits(rawSplits);
  return {
    shadows: [0, shadow],
    darks: [shadow, midtone],
    lights: [midtone, highlight],
    highlights: [highlight, 1],
  };
}

// Mirror of operators/curve/parametric.rs: the same measured table,
// interpolated the same way, so the editor shows the curve the render applies.
export function createParametricCurve(values, rawSplits) {
  const [shadowSplit, midtone, highlightSplit] = clampSplits(rawSplits);
  const [shadows, darks, lights, highlights] = ['shadows', 'darks', 'lights', 'highlights']
    .map((zone) => clamp(Number(values[zone] ?? 0), -100, 100));
  if ([shadows, darks, lights, highlights].every((value) => Math.abs(value) < 0.01)) {
    return (x) => clamp(x, 0, 1);
  }
  const split = gridWeights((50 * shadowSplit) / midtone, table.shadow_splits);
  const shadowWeights = valueWeights(shadows);
  const lightWeights = valueWeights(lights);
  const shadowKnots = blend(split.flatMap((splitWeight, r) =>
    shadowWeights.map((weight, v) => [splitWeight * weight, table.shadows[r][v]])));
  const highlightKnots = blend(valueWeights(highlights).map((weight, v) => [weight, table.highlights[v]]));
  const jointKnots = blend(valueWeights(darks).flatMap((darkWeight, d) =>
    lightWeights.map((lightWeight, l) => [darkWeight * lightWeight, table.darks_lights[d][l]])));
  const highlightRatio = (highlightSplit - midtone) / (1 - midtone);
  return (input) => {
    const x = clamp(input, 0, 1);
    let zoned;
    if (x < midtone) {
      zoned = (interpolate(shadowKnots, (x * 0.5) / midtone) * midtone) / 0.5;
    } else {
      const t = bias((x - midtone) / (1 - midtone), 1 - highlightRatio);
      const measured = (interpolate(highlightKnots, 0.5 + 0.5 * t) - 0.5) / 0.5;
      zoned = midtone + (1 - midtone) * bias(clamp(measured, 0, 1), highlightRatio);
    }
    const joint = interpolate(jointKnots, bias(zoned, 1 - midtone));
    return clamp(bias(clamp(joint, 0, 1), midtone), 0, 1);
  };
}

export function sampleParametricCurve(values, rawSplits, x) {
  return createParametricCurve(values, rawSplits)(x);
}

export function parametricCurvePath(values, rawSplits, view) {
  let path = '';
  const sample = createParametricCurve(values, rawSplits);
  for (let index = 0; index <= view; index++) {
    const x = index / view;
    const y = sample(x);
    path += `${index === 0 ? 'M' : ' L'} ${index} ${((1 - y) * view).toFixed(2)}`;
  }
  return path;
}

function valueWeights(value) {
  const grid = table.values;
  const t = (clamp(value, grid[0], grid[8]) - grid[0]) / (grid[1] - grid[0]);
  const i = Math.min(Math.floor(t), 7);
  const f = t - i;
  const coefficients = [
    (-f + 2 * f * f - f * f * f) / 2,
    (2 - 5 * f * f + 3 * f * f * f) / 2,
    (f + 4 * f * f - 3 * f * f * f) / 2,
    (-f * f + f * f * f) / 2,
  ];
  const weights = new Array(9).fill(0);
  coefficients.forEach((coefficient, offset) => {
    weights[Math.min(Math.max(i + offset - 1, 0), 8)] += coefficient;
  });
  return weights;
}

function gridWeights(value, grid) {
  const v = clamp(value, grid[0], grid[4]);
  let i = 3;
  for (let k = 0; k < 4; k++) {
    if (v <= grid[k + 1]) {
      i = k;
      break;
    }
  }
  const f = (v - grid[i]) / (grid[i + 1] - grid[i]);
  const weights = new Array(5).fill(0);
  weights[i] = 1 - f;
  weights[i + 1] = f;
  return weights;
}

function blend(curves) {
  const knots = Array.from({ length: KNOTS }, (_, k) => k / (KNOTS - 1));
  for (const [weight, deltas] of curves) {
    if (weight !== 0) {
      for (let k = 0; k < KNOTS; k++) knots[k] += weight * deltas[k];
    }
  }
  for (let k = 1; k < KNOTS; k++) knots[k] = Math.max(knots[k], knots[k - 1]);
  return knots;
}

function interpolate(knots, x) {
  const f = clamp(x, 0, 1) * (KNOTS - 1);
  const i = Math.min(Math.floor(f), KNOTS - 2);
  return knots[i] + (f - i) * (knots[i + 1] - knots[i]);
}

function bias(t, b) {
  return t / ((1 / b - 2) * (1 - t) + 1);
}
