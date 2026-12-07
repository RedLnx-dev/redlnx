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

import { invoke } from '../library-bridge.js';

export function canMergePhotos(assets) {
  const count = new Set(assets.map((asset) => asset.asset_id)).size;
  return count >= 2 && count <= 32 && assets.every((asset) => asset.asset_id && ['raw', 'dng'].includes(asset.kind));
}

// `onsaved(asset)` lets the caller place the result itself; it returns what
// restores the caller's previous selection. Without it the library selects it.
export function openPhotoMerge(kind, assets, onsaved = null) {
  window.dispatchEvent(new CustomEvent('redlnx:photo-merge-open', {
    detail: { kind, assets: [...new Map(assets.map((asset) => [asset.asset_id, asset])).values()], onsaved },
  }));
}

export const mergeHdr = (assets, onsaved) => openPhotoMerge('hdr', assets, onsaved);
export const mergePanorama = (assets, onsaved) => openPhotoMerge('panorama', assets, onsaved);

export const setMergeStacked = (assetId, stacked) =>
  invoke('library_set_merge_stacked', { assetId, stacked });

// The clicked photo goes on top of the stack.
export const createStack = (top, assets) =>
  invoke('library_create_stack', {
    topId: top.asset_id,
    assetIds: [...new Set(assets.map((asset) => asset.asset_id))],
  });

export const canStackPhotos = (assets) => new Set(assets.map((asset) => asset.asset_id)).size >= 2;

// The title and the counted label of a stack, by what made it. A RAW and its
// camera JPEG or HEIC read as the pair they are, never as a count.
const STACK_LABELS = {
  panorama: ['catalog.panoramaStack', 'catalog.panoramaStackCount'],
  hdr: ['catalog.hdrStack', 'catalog.hdrStackCount'],
  stack: ['catalog.photoStack', 'catalog.photoStackCount'],
  raw_jpeg: ['catalog.rawJpegPair', 'catalog.rawJpegPair'],
  raw_heic: ['catalog.rawHeicPair', 'catalog.rawHeicPair'],
};
export const stackTitleKey = (role) => (STACK_LABELS[role] || STACK_LABELS.stack)[0];
export const stackCountKey = (role) => (STACK_LABELS[role] || STACK_LABELS.stack)[1];

export const isPairRole = (role) => role === 'raw_jpeg' || role === 'raw_heic';
// Only a merge's lineage can rebuild a stack: any other one, unstacked, is gone.
export const isMergeRole = (role) => role === 'hdr' || role === 'panorama';

// Every photo of a page can head a stack: a merge result, an lrcat stack's
// top, one grouped here.
export async function mergeStacks(assets) {
  const ids = [...new Set(assets.map((asset) => asset.asset_id).filter(Boolean))];
  const stacks = [];
  for (let offset = 0; offset < ids.length; offset += 2000) {
    stacks.push(...await invoke('library_merge_stacks', { assetIds: ids.slice(offset, offset + 2000) }));
  }
  return Object.fromEntries([
    ...ids.map((id) => [id, null]),
    ...stacks.map((stack) => [stack.derived_asset_id, stack]),
  ]);
}
