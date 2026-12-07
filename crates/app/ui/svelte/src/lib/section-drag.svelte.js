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

import { beginPointerDrag } from './pointer-drag.js';

// Pointer-driven (not HTML5 drag and drop, which the webview's file-drop
// handling can swallow): sections carry `data-section-key`/`data-section-side`,
// rails `data-section-rail`, so an empty rail is still a target.
export const sectionDrag = $state({ key: null, overKey: null, overSide: null, edge: 'before' });

const EDGE_SCROLL = 48;
const SCROLL_STEP = 14;

function targetAt(motion, selfKey) {
  const element = document.elementFromPoint(motion.clientX, motion.clientY);
  const section = element?.closest?.('[data-section-key]');
  if (section) {
    if (section.dataset.sectionKey === selfKey) return null;
    const box = section.getBoundingClientRect();
    return {
      key: section.dataset.sectionKey,
      side: section.dataset.sectionSide,
      edge: motion.clientY < box.top + box.height / 2 ? 'before' : 'after',
    };
  }
  const rail = element?.closest?.('[data-section-rail]');
  return rail ? { key: null, side: rail.dataset.sectionRail, edge: 'after' } : null;
}

function scrollNearEdge(motion) {
  const rail = document.elementFromPoint(motion.clientX, motion.clientY)?.closest?.('[data-section-rail]');
  if (!rail) return;
  const box = rail.getBoundingClientRect();
  if (motion.clientY < box.top + EDGE_SCROLL) rail.scrollBy(0, -SCROLL_STEP);
  else if (motion.clientY > box.bottom - EDGE_SCROLL) rail.scrollBy(0, SCROLL_STEP);
}

function reset() {
  sectionDrag.key = null;
  sectionDrag.overKey = null;
  sectionDrag.overSide = null;
  sectionDrag.edge = 'before';
}

/** Drag `key` from its handle; `drop({ side, overKey, edge })` runs on release over a target. */
export function startSectionDrag(event, key, drop) {
  beginPointerDrag(event, {
    threshold: 4,
    onstart: () => {
      sectionDrag.key = key;
    },
    onmove: (motion) => {
      scrollNearEdge(motion);
      const target = targetAt(motion, key);
      sectionDrag.overKey = target?.key ?? null;
      sectionDrag.overSide = target?.side ?? null;
      sectionDrag.edge = target?.edge ?? 'before';
    },
    onfinish: (_end, { dragging, cancelled }) => {
      const { overKey, overSide, edge } = sectionDrag;
      reset();
      if (dragging && !cancelled && overSide) drop({ side: overSide, overKey, edge });
    },
  });
}
