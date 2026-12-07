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

import { previewContentRect } from './preview-geometry.js';

let active = null;

/** Viewer point under a client position, or null outside the displayed photo. */
export function viewerPointAt(event, image) {
  const root = image.parentElement;
  const rect = previewContentRect(image, root);
  if (!rect) return null;
  const rootRect = root.getBoundingClientRect();
  const x = (event.clientX - rootRect.left - rect.x) / rect.width;
  const y = (event.clientY - rootRect.top - rect.y) / rect.height;
  if (x < 0 || x > 1 || y < 0 || y > 1) return null;
  return { x, y, clientX: event.clientX, clientY: event.clientY, contentRect: rect };
}

/**
 * Own the one active interaction over the Manual Edit viewer.
 *
 * Coordinates are fractions of the final displayed image. Domain-specific
 * inversion and sampling stay in each click callback's backend. `onMove` gets
 * local viewer data only; nothing renders or calls Tauri on pointer movement.
 */
export function beginViewerPick({ mode, onCommit, onMove, onLeave, onCancel }) {
  active?.();
  const image = document.getElementById('me-svelte-preview-image');
  if (!image) {
    onCancel?.();
    return () => {};
  }

  let ended = false;
  const modeClass = `viewer-picking-${mode}`;
  image.classList.add('viewer-picking', modeClass);

  const finish = (notify = false, event = null) => {
    if (ended) return;
    ended = true;
    image.classList.remove('viewer-picking', modeClass);
    image.removeEventListener('pointermove', move);
    image.removeEventListener('pointerleave', leave);
    document.removeEventListener('click', click, true);
    document.removeEventListener('keydown', key, true);
    if (active === cancelActive) active = null;
    if (notify) onCancel?.(event);
  };
  const move = (event) => onMove?.(viewerPointAt(event, image));
  const leave = () => onLeave?.();
  const click = (event) => {
    if (event.target !== image) {
      finish(true, event);
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    const point = viewerPointAt(event, image);
    if (!point) {
      finish(true);
      return;
    }
    finish(false);
    onCommit?.(point);
  };
  const key = (event) => {
    if (event.key === 'Escape') finish(true);
  };

  image.addEventListener('pointermove', move);
  image.addEventListener('pointerleave', leave);
  document.addEventListener('click', click, true);
  document.addEventListener('keydown', key, true);
  const cancelActive = () => finish(true);
  active = cancelActive;
  return () => finish(false);
}
