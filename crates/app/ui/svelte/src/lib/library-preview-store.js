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

// The stored-preview entries of a library photo: their keys, and what happens
// to the ones on screen when an edited photo's files are rewritten.

import { reloadStoredPreview } from '../../shared/previews.js';

export const previewVariantId = (asset) =>
  asset?.variant_id && asset?.variant_kind && asset.variant_kind !== 'master'
    ? String(asset.variant_id)
    : null;

export const libraryPreviewKey = (assetId, tier, variantId = null) =>
  variantId ? `library:${assetId}:${variantId}:${tier}` : `library:${assetId}:${tier}`;

/// The zoom frame is the preview embedded in the file, which never holds an
/// edit: a photo with a saved develop, or a virtual copy, whose develop is its
/// own, keeps the rendition on screen.
export const usesFileForZoom = (item) => !item?.developed && !previewVariantId(item);

/// After the develop rendition replaced an asset's (or virtual copy's) stored
/// files, swap the grid and viewer URLs already on screen.
export const reloadLibraryPreviews = (assetId, variantId = null) => {
  const args = variantId ? { assetId, variantId } : { assetId };
  return Promise.all([
    reloadStoredPreview(libraryPreviewKey(assetId, 'grid', variantId), 'library_thumbnail', args),
    reloadStoredPreview(libraryPreviewKey(assetId, 'viewer', variantId), 'library_preview_large', args),
  ]);
};
