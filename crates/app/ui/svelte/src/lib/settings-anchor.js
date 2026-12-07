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

// Resolve links after the category is visible, including links received before
// Settings has finished its initial load.
import { navigateTo } from './shell-bridge.js';

const EVENT = 'redlnx:settings-anchor';
const RESOLVE_FRAMES = 30;
let pendingAnchor = null;

export function openSettingsAt(anchor) {
  pendingAnchor = anchor;
  navigateTo('settings');
  window.dispatchEvent(new CustomEvent(EVENT, { detail: { anchor } }));
}

export function onSettingsAnchor(selectCategory = () => {}) {
  let disposed = false;
  let revision = 0;
  const scrollTo = (anchor, framesLeft, request) => {
    if (disposed || request !== revision) return;
    const target = document.querySelector(`[data-settings-anchor="${anchor}"]`);
    if (target?.getClientRects().length) {
      target.scrollIntoView({ block: 'start' });
      target.focus?.({ preventScroll: true });
      return;
    }
    if (framesLeft > 0) requestAnimationFrame(() => scrollTo(anchor, framesLeft - 1, request));
  };
  const resolve = async (anchor) => {
    if (!anchor || !/^[a-z-]+$/.test(anchor)) return;
    const request = ++revision;
    pendingAnchor = null;
    await selectCategory(anchor);
    scrollTo(anchor, RESOLVE_FRAMES, request);
  };
  const handle = (event) => { void resolve(event.detail?.anchor); };
  window.addEventListener(EVENT, handle);
  if (pendingAnchor) void resolve(pendingAnchor);
  return () => {
    disposed = true;
    window.removeEventListener(EVENT, handle);
  };
}
