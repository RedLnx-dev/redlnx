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

import { manualEdit } from './store-bridge.js';
import { invoke } from '../../core/tauri.js';
import { orientedPhotoSize } from './aspect-ratios.js';

// The renderer owns the homography and crop fit, including perspective.
export async function resolveCrop(transform, state) {
  const crop = { ...transform.crop, enabled: true };
  if (!invoke || crop.constrain_to_image === false) return crop;
  return invoke('resolve_transform_crop', { ...orientedPhotoSize(state), transform: { ...transform, crop } });
}

// The renderer's own bound on the canvas (`canvas_window`), in frames.
const MAX_SPAN = 3;

// The crop tool's canvas, `[left, top, right, bottom]` in fractions of the
// frame: all the viewer shows with the frame at one size, `room` pixels in from
// its edges, whatever the angle. A turned photo runs off those edges. No wider
// than a photo turned any way, but for a warped one.
export function cropCanvas(state, pane, room) {
  const { width, height } = orientedPhotoSize(state);
  const [across, down] = [pane.width - 2 * room, pane.height - 2 * room];
  if (!(width > 0) || !(height > 0) || !(across > 0) || !(down > 0)) return null;
  const unit = Math.max(width / across, height / down);
  const warped = ['vertical', 'horizontal', 'aspect', 'offset_x', 'offset_y'].some((key) => state.transform?.perspective?.[key]);
  const widest = warped ? Infinity : Math.hypot(width, height);
  const spans = [[pane.width, width], [pane.height, height]]
    .map(([shown, side]) => Math.min(MAX_SPAN, Math.min(shown * unit, widest) / side));
  const [x, y] = spans.map((span) => (span - 1) / 2);
  return [-x, -y, 1 + x, 1 + y];
}

// A crop of the frame in fractions of the canvas it is drawn on.
export function cropOnCanvas(crop, window) {
  if (!window) return crop;
  const [left, top, right, bottom] = window;
  const [width, height] = [right - left, bottom - top];
  return {
    left: (crop.left - left) / width,
    top: (crop.top - top) / height,
    right: (crop.right - left) / width,
    bottom: (crop.bottom - top) / height,
  };
}

export function cropIsConstrained(adjustments) {
  return adjustments?.transform?.crop?.constrain_to_image !== false;
}

export function setCropConstrained(on) {
  const state = manualEdit.getState();
  const transform = state.adjustments?.transform;
  if (!transform) return;
  const constrained = !!on;
  const crop = transform.crop ?? {};
  manualEdit.setAdjustmentsPath('transform', {
    ...transform,
    constrain_crop: constrained,
    crop: {
      ...crop,
      constrain_to_image: constrained,
    },
  });
}

// The angle the render straightens by: a sidecar can carry it in the crop alone.
export function straightenOf(transform) {
  const rotation = Number(transform?.rotation) || 0;
  return Math.abs(rotation) > 1e-4 ? rotation : Number(transform?.crop?.angle) || 0;
}

export function applyStraighten(angle) {
  const state = manualEdit.getState();
  const transform = state.adjustments?.transform;
  if (!transform) return;
  const degrees = Number(angle) || 0;
  manualEdit.setAdjustmentsPaths([
    ['transform.rotation', degrees],
    ['transform.crop.angle', 0],
  ], 'transform.rotation');
}

export function applyCropRect(rect, aspectRatio, options = undefined) {
  const state = manualEdit.getState();
  const transform = state.adjustments?.transform;
  if (!transform?.crop || !rect) return;
  manualEdit.setAdjustmentsPath(
    'transform.crop',
    {
      ...transform.crop,
      left: rect.left,
      top: rect.top,
      right: rect.right,
      bottom: rect.bottom,
      aspect_ratio: aspectRatio,
      enabled: true,
    },
    options,
  );
}

// Upright's Level is the straighten: the roll alone, from the detected lines
// and, on a GPU, GeoCalib. Rejects when it finds nothing to level.
export async function levelTransform(transform) {
  const result = await invoke('upright_auto', { mode: 'Level', settings: transform });
  return result.transform;
}

const RATIO_BY_ASPECT = {
  Square: 'square',
  Ratio3x4: 'portrait3x4',
  Ratio4x3: 'landscape4x3',
  Ratio4x5: 'portrait4x5',
  Ratio5x4: 'landscape5x4',
  Ratio7x5: 'landscape7x5',
  Ratio5x7: 'portrait5x7',
  Ratio3x2: 'landscape3x2',
  Ratio2x3: 'portrait2x3',
  Ratio16x9: 'landscape16x9',
  Ratio9x16: 'portrait9x16',
  Ratio21x9: 'ultrawide21x9',
};

export function cropRectForAspect(suggestion, aspect = 'Original') {
  const ratio = RATIO_BY_ASPECT[aspect];
  return (ratio && suggestion?.crops?.find((crop) => crop.ratio === ratio)?.rect) || suggestion?.original || null;
}

export function centredRectForRatio(ratio, width, height) {
  if (!(ratio > 0)) return null;
  const frame = (Number(width) || 1) / (Number(height) || 1);
  const cropWidth = ratio < frame ? ratio / frame : 1;
  const cropHeight = ratio > frame ? frame / ratio : 1;
  const left = (1 - cropWidth) / 2;
  const top = (1 - cropHeight) / 2;
  return { left, top, right: 1 - left, bottom: 1 - top };
}
