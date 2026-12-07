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

import { orderAfterDrop } from './collection-tree.js';
import { beginPointerDrag } from '../pointer-drag.js';

const DRAG_THRESHOLD = 4;

export const reorderDrag = $state({ key: null, overKey: null, edge: 'before' });

let dragEnded = false;
let dropClaimed = false;

export function reorderOwnsDrop() {
  return Boolean(reorderDrag.overKey) || dropClaimed;
}

function reset() {
  reorderDrag.key = null;
  reorderDrag.overKey = null;
  reorderDrag.edge = 'before';
}

export function consumeDragClick() {
  const ended = dragEnded;
  dragEnded = false;
  return ended;
}

function dropTarget(event, allowed, siblings, selfKey) {
  const row = document
    .elementFromPoint(event.clientX, event.clientY)
    ?.closest?.('[data-tree-key]');
  const key = row?.dataset.treeKey;
  if (!key || key === selfKey || !allowed.has(key)) return null;
  const box = row.getBoundingClientRect();
  if (!siblings.has(key) && event.clientY > box.top + box.height / 4 &&
      event.clientY < box.bottom - box.height / 4) return null;
  return { key, edge: event.clientY < box.top + box.height / 2 ? 'before' : 'after' };
}

export function startReorder(event, node, { siblings, targets = siblings, commit, reparent }) {
  dropClaimed = false;
  if (event.button !== 0 || targets.length < 2) return;
  const allowed = new Set(targets.map((target) => target.key));
  const siblingKeys = new Set(siblings.map((sibling) => sibling.key));
  beginPointerDrag(event, {
    threshold: DRAG_THRESHOLD,
    onstart: () => {
      reorderDrag.key = node.key;
    },
    onmove: (motion) => {
      const target = dropTarget(motion, allowed, siblingKeys, node.key);
      reorderDrag.overKey = target?.key ?? null;
      reorderDrag.edge = target?.edge ?? 'before';
    },
    onfinish: (_end, { dragging, cancelled }) => {
      const { overKey, edge } = reorderDrag;
      dropClaimed = dragging && Boolean(overKey) && !cancelled;
      reset();
      dragEnded = dragging;
      if (dragEnded) {
        window.addEventListener('pointerdown', () => { dragEnded = false; dropClaimed = false; }, {
          once: true,
          capture: true,
        });
      }
      if (!dragging || !overKey || cancelled) return;
      if (!siblingKeys.has(overKey)) {
        reparent?.(targets.find((target) => target.key === overKey), edge);
        return;
      }
      const order = orderAfterDrop(siblings, node.key, overKey, edge);
      if (order) commit(order);
    },
  });
}
