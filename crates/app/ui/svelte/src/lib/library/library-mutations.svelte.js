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
import { announceMovedPhotos, atPathsNow, onPhotosMoved } from '../moved-photos.js';
import { librarySelection, updateSelectedAssets } from './library-selection.svelte.js';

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

onPhotosMoved((pathNow) => {
  const selected = Object.values(librarySelection.assets);
  const moved = atPathsNow(selected, pathNow);
  if (moved !== selected) updateSelectedAssets(moved);
});

void onLibraryMutation((payload) => {
  if (reduceLibraryMutation(libraryMutations, payload, routes)) announceMovedPhotos(payload);
});
