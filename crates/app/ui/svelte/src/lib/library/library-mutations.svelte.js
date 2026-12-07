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

import { onLibraryMutation } from '../library-bridge.js';
import {
  applyLibraryBrowseMutation,
  applyLibraryTimelineMutation,
} from './library-filter.svelte.js';
import { invalidateScopeCovers } from './scope-cover.svelte.js';

export const libraryMutations = $state({ lastSequence: 0 });

export function reduceLibraryMutation(state, payload, routes) {
  const sequence = Number(payload?.sequence || 0);
  if (sequence && sequence <= state.lastSequence) return false;
  if (sequence) state.lastSequence = sequence;
  if (payload?.timeline) routes.timeline(payload);
  if (payload?.browse) routes.browse(payload);
  if (payload?.covers) routes.covers(payload);
  return true;
}

const routes = {
  timeline: applyLibraryTimelineMutation,
  browse: applyLibraryBrowseMutation,
  covers: invalidateScopeCovers,
};

void onLibraryMutation((payload) => reduceLibraryMutation(libraryMutations, payload, routes));
