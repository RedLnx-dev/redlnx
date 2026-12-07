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

/** Stored height in px, clamped to `[min, max]`, or null when unset or below `min`. */
export function loadHeight(key, min, max = Infinity) {
  try {
    const stored = Number(localStorage.getItem(key));
    return Number.isFinite(stored) && stored >= min ? Math.min(max, stored) : null;
  } catch (_) {
    return null;
  }
}

/** Remove a stored height so the panel returns to its default size. */
export function clearHeight(key) {
  try {
    localStorage.removeItem(key);
  } catch (_) {}
}

/** Vertical drag from a resize handle: `apply(px)` live, stored on release, Escape restores. */
export function dragHeight(event, { key, start, min, max = Infinity, apply }) {
  const startY = event.clientY;
  let height = start;
  beginPointerDrag(event, {
    threshold: 0,
    onstart: () => {},
    onmove: (motion) => {
      height = Math.round(Math.min(max, Math.max(min, start + motion.clientY - startY)));
      apply(height);
    },
    onfinish: (_end, { dragging, cancelled }) => {
      if (cancelled) apply(start);
      else if (dragging) {
        try {
          localStorage.setItem(key, String(height));
        } catch (_) {
          // The height still applies for this session.
        }
      }
    },
  });
}

/** Stored column share in `[min, max]`, or `fallback` when unset. */
export function loadSplit(key, { initial, min, max }) {
  try {
    const stored = Number(localStorage.getItem(key));
    return Number.isFinite(stored) && stored > 0 ? Math.min(max, Math.max(min, stored)) : initial;
  } catch (_) {
    return initial;
  }
}

/** Remove a stored column split so it returns to its default share. */
export function clearSplit(key) {
  try {
    localStorage.removeItem(key);
  } catch (_) {}
}

/** Horizontal drag of a column split handle inside `container`. */
export function dragSplit(event, { container, key, cssVar, min, max, initial, apply }) {
  if (!container) return;
  const style = getComputedStyle(container);
  const padLeft = parseFloat(style.paddingLeft) || 0;
  const left = container.getBoundingClientRect().left + container.clientLeft + padLeft;
  const width = container.clientWidth - padLeft - (parseFloat(style.paddingRight) || 0);
  if (!(width > 0)) return;
  const start = parseFloat(style.getPropertyValue(cssVar)) / 100 || initial;
  let share = start;
  beginPointerDrag(event, {
    threshold: 0,
    onstart: () => {},
    onmove: (motion) => {
      share = Math.min(max, Math.max(min, (motion.clientX - left) / width));
      apply(share);
    },
    onfinish: (_end, { dragging, cancelled }) => {
      if (cancelled) apply(start);
      else if (dragging) {
        try {
          localStorage.setItem(key, share.toFixed(3));
        } catch (_) {}
      }
    },
  });
}
