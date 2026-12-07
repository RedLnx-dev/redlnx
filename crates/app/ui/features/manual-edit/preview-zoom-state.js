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

const EMPTY_VIEW = Object.freeze({
  zoom: 1,
  panX: 0,
  panY: 0,
  ready: false,
  viewport: Object.freeze({ x: 0, y: 0, width: 1, height: 1 }),
});

const listeners = new Set();
let controller = null;
let current = EMPTY_VIEW;

export function getPreviewZoomState() {
  return current;
}

export function subscribePreviewZoom(listener) {
  listeners.add(listener);
  listener(current);
  return () => listeners.delete(listener);
}

export function fitPreviewZoom() {
  controller?.fit();
}

export function oneToOnePreviewZoom(anchor = null) {
  controller?.oneToOne(anchor);
}

export function setPreviewZoom(next) {
  controller?.setView(next);
}

export function publishPreviewZoom(next) {
  current = next;
  for (const listener of listeners) listener(next);
}

export function activatePreviewZoom(next) {
  controller = next;
}

export function deactivatePreviewZoom(active) {
  if (controller !== active) return;
  controller = null;
  publishPreviewZoom(EMPTY_VIEW);
}
