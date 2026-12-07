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
export const MIN_CROP_EXTENT = 0.02;

const STRAIGHTEN_MIN_RADIUS = 1e-6;

export function straightenAngle({
  startAngle,
  centre,
  startPointer,
  pointer,
  min = -45,
  max = 45,
}) {
  const from = pointerAngle(centre, startPointer);
  const to = pointerAngle(centre, pointer);
  if (from === null || to === null) return clamp(startAngle, min, max);
  return clamp(startAngle + wrapDegrees(to - from), min, max);
}

function pointerAngle(centre, pointer) {
  const dx = pointer.x - centre.x;
  const dy = pointer.y - centre.y;
  if (Math.hypot(dx, dy) < STRAIGHTEN_MIN_RADIUS) return null;
  return (Math.atan2(dy, dx) * 180) / Math.PI;
}

function wrapDegrees(degrees) {
  return degrees - 360 * Math.round(degrees / 360);
}

export function resizeCrop({ crop, handle, pointerFrac, ratio = null, min = MIN_CROP_EXTENT }) {
  const dirs = {
    west: String(handle).includes('w'),
    east: String(handle).includes('e'),
    north: String(handle).includes('n'),
    south: String(handle).includes('s'),
  };
  if (!dirs.west && !dirs.east && !dirs.north && !dirs.south) return { ...crop };
  if (!(ratio > 0)) return freeform(crop, dirs, pointerFrac, min);
  return ratioLocked(crop, dirs, pointerFrac, ratio, min);
}

function freeform(crop, dirs, f, min) {
  let { L, T, R, B } = crop;
  if (dirs.west) L = clamp(f.fx, 0, R - min);
  if (dirs.east) R = clamp(f.fx, L + min, 1);
  if (dirs.north) T = clamp(f.fy, 0, B - min);
  if (dirs.south) B = clamp(f.fy, T + min, 1);
  return { L, T, R, B };
}

function ratioLocked(crop, dirs, f, ratio, min) {
  const cx = (crop.L + crop.R) / 2;
  const cy = (crop.T + crop.B) / 2;
  const anchorX = dirs.west ? crop.R : dirs.east ? crop.L : null;
  const anchorY = dirs.north ? crop.B : dirs.south ? crop.T : null;
  const roomW = anchorX === null ? 2 * Math.min(cx, 1 - cx) : dirs.west ? anchorX : 1 - anchorX;
  const roomH = anchorY === null ? 2 * Math.min(cy, 1 - cy) : dirs.north ? anchorY : 1 - anchorY;

  const hi = Math.min(roomH, roomW / ratio);
  const lo = Math.min(hi, Math.max(min, min / ratio));
  const h = clamp(wantedHeight(f, anchorX, anchorY, ratio), lo, hi);
  const w = h * ratio;

  const L = anchorX === null ? cx - w / 2 : dirs.west ? anchorX - w : anchorX;
  const T = anchorY === null ? cy - h / 2 : dirs.north ? anchorY - h : anchorY;
  return { L: clamp01(L), T: clamp01(T), R: clamp01(L + w), B: clamp01(T + h) };
}

function wantedHeight(f, anchorX, anchorY, ratio) {
  if (anchorY === null) return Math.abs(f.fx - anchorX) / ratio;
  if (anchorX === null) return Math.abs(f.fy - anchorY);
  return (Math.abs(f.fx - anchorX) / ratio + Math.abs(f.fy - anchorY)) / 2;
}

function clamp01(v) {
  return clamp(v, 0, 1);
}
