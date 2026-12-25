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

// Hands on the sheet: a photo carried from place to place, and the lines a
// place snaps to while it is moved or stretched.

import { beginPointerDrag } from '../pointer-drag.js';
import { MIN_CELL_MM } from './sheet.js';

/// The photo in the hand: its key, where the pointer is and the place under it.
export const carried = $state({ key: null, x: 0, y: 0, over: null });

const placeUnder = (event) =>
  document.elementFromPoint(event.clientX, event.clientY)?.closest('[data-print-cell]')?.dataset.printCell ?? null;

/// Carries the photo `key` from `event` on; `drop(cellId)` when it is let go
/// over a place.
export function carryPhoto(event, key, drop) {
  beginPointerDrag(event, {
    onstart: () => Object.assign(carried, { key, x: event.clientX, y: event.clientY, over: null }),
    onmove: (motion) => Object.assign(carried, { x: motion.clientX, y: motion.clientY, over: placeUnder(motion) }),
    onfinish: (_, { dragging, cancelled }) => {
      const { over } = carried;
      Object.assign(carried, { key: null, over: null });
      if (dragging && !cancelled && over) drop(over);
    },
  });
}

const nearest = (points, lines, reach) => {
  let best = null;
  for (const point of points) {
    for (const line of lines) {
      const off = line - point;
      if (Math.abs(off) <= reach && (!best || Math.abs(off) < Math.abs(best.off))) best = { off, line };
    }
  }
  return best;
};

/// What a box can line up with: the page, its margins and middle, and the
/// edges of the others, a `gap` away too.
export function snapLines({ width, height }, { margins, grid }, others) {
  const along = (size, first, last, at, extent, gap) => [
    0, first, size / 2, size - last, size,
    ...others.flatMap((box) => [box[at], box[at] + box[extent], box[at] - gap, box[at] + box[extent] + gap, box[at] + box[extent] / 2]),
  ];
  return {
    x: along(width, margins.left, margins.right, 'x', 'width', grid.gapX),
    y: along(height, margins.top, margins.bottom, 'y', 'height', grid.gapY),
  };
}

/// `box` moved to the nearest lines within `reach`, and the lines it met.
export function snapMove(box, lines, reach) {
  const x = nearest([box.x, box.x + box.width / 2, box.x + box.width], lines.x, reach);
  const y = nearest([box.y, box.y + box.height / 2, box.y + box.height], lines.y, reach);
  return { box: { ...box, x: box.x + (x?.off ?? 0), y: box.y + (y?.off ?? 0) }, met: { x: x?.line ?? null, y: y?.line ?? null } };
}

/// `box` with the sides named by `handle` ('n', 'se', ...) moved by the
/// pointer, on a snap line when one is near, in its own proportions if `locked`.
export function stretch(box, handle, dx, dy, lines, reach, locked) {
  let { x, y } = box;
  let right = box.x + box.width;
  let bottom = box.y + box.height;
  const met = { x: null, y: null };
  const to = (value, axis) => {
    const line = nearest([value], lines[axis], reach);
    met[axis] = line?.line ?? null;
    return line?.line ?? value;
  };
  if (handle.includes('w')) x = Math.min(to(x + dx, 'x'), right - MIN_CELL_MM);
  if (handle.includes('e')) right = Math.max(to(right + dx, 'x'), x + MIN_CELL_MM);
  if (handle.includes('n')) y = Math.min(to(y + dy, 'y'), bottom - MIN_CELL_MM);
  if (handle.includes('s')) bottom = Math.max(to(bottom + dy, 'y'), y + MIN_CELL_MM);
  let width = right - x;
  let height = bottom - y;
  if (locked) {
    const shape = box.width / box.height;
    if (handle === 'n' || handle === 's' || (handle.length === 2 && height * shape > width)) width = height * shape;
    else height = width / shape;
    if (handle.includes('w')) x = right - width;
    if (handle.includes('n')) y = bottom - height;
  }
  return { box: { ...box, x, y, width, height }, met };
}
