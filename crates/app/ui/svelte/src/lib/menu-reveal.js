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

import { motionEasing, motionMs } from '../motion-preference.js';

const tokenNumber = (node, name) => Number.parseFloat(getComputedStyle(node).getPropertyValue(name));

// Popover entrance from the trigger side, faster exit; transform/opacity only.
// `offset` gives the side (negative: drops from above); its size follows
// --motion-shift so the reduced setting leaves a plain fade. `origin: null`
// keeps the caller's own transform-origin; `enter: false` appears at once
// (context menus open too often to animate) and only fades out.
export function menuReveal(node, { offset = -4, origin, enter = true } = {}) {
  const anchor = origin === undefined ? (offset < 0 ? 'top center' : 'bottom center') : origin;
  return ({ direction }) => {
    const out = direction === 'out';
    if (!out && !enter) return { duration: 0 };
    const shift = Math.sign(offset) * (tokenNumber(node, '--motion-shift') || 0);
    const from = enter ? tokenNumber(node, '--motion-scale-in') || 1 : 1;
    return {
      duration: motionMs(out ? '--dur-out' : '--dur-popover'),
      easing: motionEasing('--ease-out'),
      css: (t, u) =>
        `opacity: ${t};` +
        (enter ? ` transform: translateY(${u * shift}px) scale(${from + t * (1 - from)});` : '') +
        (anchor ? ` transform-origin: ${anchor};` : ''),
    };
  };
}
