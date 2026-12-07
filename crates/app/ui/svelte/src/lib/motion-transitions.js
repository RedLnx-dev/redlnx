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

import { fade, fly, scale, slide } from 'svelte/transition';
import { flip } from 'svelte/animate';
import { motionEasing, motionMs } from '../motion-preference.js';

// Svelte transitions on the motion tokens (tokens.css), read when they run so
// the reduced setting applies: fades stay short, movement becomes instant.
// Exits use --dur-out, faster than the entrance.
const enterOrExit = (direction, enter) => motionMs(direction === 'out' ? '--dur-out' : enter);

export function reveal(node, params = {}) {
  return slide(node, { ...params, duration: motionMs('--dur-base'), easing: motionEasing('--ease-out') });
}

export function toastIn(node, { x = 24, y = 0 } = {}) {
  return ({ direction }) => {
    const moves = Number.parseFloat(getComputedStyle(node).getPropertyValue('--motion-shift'));
    return fly(node, {
      x: moves ? x : 0,
      y: moves ? y : 0,
      duration: enterOrExit(direction, '--dur-toast'),
      easing: motionEasing('--ease-out'),
    });
  };
}

export function reorder(node, positions) {
  return flip(node, positions, { duration: motionMs('--dur-base'), easing: motionEasing('--ease-in-out') });
}

// For surfaces opened by a key or a right click: they appear at once and only
// fade out.
export function exitFade(node) {
  return ({ direction }) =>
    direction === 'out' ? fade(node, { duration: motionMs('--dur-out'), easing: motionEasing('--ease-out') }) : { duration: 0 };
}

// Modal entrance: the scrim fades, the dialog grows from its centre. The exit
// is instant, so a closing modal never takes a second click.
export function modalScrim(node) {
  return fade(node, { duration: motionMs('--dur-modal'), easing: motionEasing('--ease-out') });
}

export function modalSurface(node) {
  const start = Number.parseFloat(getComputedStyle(node).getPropertyValue('--motion-scale-in')) || 1;
  return scale(node, { start, duration: motionMs('--dur-modal'), easing: motionEasing('--ease-out') });
}
