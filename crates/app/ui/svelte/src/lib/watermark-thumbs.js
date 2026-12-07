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

import { jpegBytesToDataUrl } from '../../features/manual-edit/api.js';
import { toWireDefinition } from './watermark.js';
import { watermarkPreview } from './watermark-bridge.js';

/// A definition keeps its own placement, so its mark is a small part of the frame
/// and the crop enlarges it; a portrait already fills the frame it is drawn on.
export const THUMB_LONG_EDGE = 384;
export const PORTRAIT_LONG_EDGE = 192;

/// Shared with the tile's `aspect-ratio` in WatermarkThumb: disagree and the crop
/// stretches the mark.
export const THUMB_RATIO = 1.5;

/// A key is the content, so eviction costs a recomposite and never a wrong frame.
const CACHE_MAX = 96;
const cache = new Map();

export function thumbKey(definition, ground, longEdge = THUMB_LONG_EDGE) {
  return `${ground}|${longEdge}|${JSON.stringify(toWireDefinition(definition))}`;
}

export function watermarkThumb(definition, ground, longEdge = THUMB_LONG_EDGE) {
  const key = thumbKey(definition, ground, longEdge);
  const hit = cache.get(key);
  if (hit) return hit;
  const pending = watermarkPreview(toWireDefinition(definition), ground, 1.5, longEdge)
    .then((frame) =>
      frame
        ? {
            src: jpegBytesToDataUrl(new Uint8Array(frame.jpeg)),
            width: frame.width,
            height: frame.height,
            boxes: frame.placed || [],
          }
        : null,
    )
    .catch(() => null);
  cache.set(key, pending);
  if (cache.size > CACHE_MAX) cache.delete(cache.keys().next().value);
  return pending;
}

/// The union of the placed boxes, padded, grown to `aspect`, slid inside the
/// frame. Null when nothing was placed: the caller draws a placeholder rather
/// than a picture of empty ground.
export function markWindow(thumb, aspect, pad = 0.18) {
  if (!thumb?.width || !thumb?.height || !thumb.boxes?.length) return null;
  const left = Math.min(...thumb.boxes.map((box) => box.x));
  const top = Math.min(...thumb.boxes.map((box) => box.y));
  const right = Math.max(...thumb.boxes.map((box) => box.x + box.width));
  const bottom = Math.max(...thumb.boxes.map((box) => box.y + box.height));
  const margin = Math.max(right - left, bottom - top) * pad;
  let width = Math.min(thumb.width, right - left + margin * 2);
  let height = Math.min(thumb.height, bottom - top + margin * 2);
  if (width / height > aspect) height = Math.min(thumb.height, width / aspect);
  else width = Math.min(thumb.width, height * aspect);
  const x = Math.max(0, Math.min(thumb.width - width, (left + right) / 2 - width / 2));
  const y = Math.max(0, Math.min(thumb.height - height, (top + bottom) / 2 - height / 2));
  return { x, y, width, height };
}
