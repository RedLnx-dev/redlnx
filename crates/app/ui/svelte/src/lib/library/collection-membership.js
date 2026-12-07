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

import {
  libraryCollectionAddAssets,
  libraryCollectionToggleAssets,
  libraryCollectionTransferAssets,
  showToast,
  t,
} from '../library-bridge.js';
import { libraryBrowser } from './library-browser.svelte.js';
import { libraryView } from './library-view.svelte.js';
import { libraryFilter } from './library-filter.svelte.js';

export function collectionSource() {
  return libraryView.mode === 'collections'
    ? { id: libraryBrowser.collectionId, nested: libraryBrowser.includeNested }
    : { id: libraryFilter.facets?.collection_id ?? null, nested: true };
}

export async function moveAssetsToCollection(source, collectionId, name, assetIds) {
  if (!source?.id || source.id === collectionId) return false;
  try {
    await libraryCollectionTransferAssets(source.id, collectionId, assetIds, source.nested);
    showToast(t('catalog.collectionsMoved', { count: assetIds.length, name }), 'success');
    return true;
  } catch (failure) {
    showToast(t('catalog.collectionsMoveFailed', { error: String(failure) }), 'error');
    return false;
  }
}

/// B in the library: the selection goes into the target collection, or comes
/// out of it when all of it is in already.
export async function toggleTargetCollection(collectionId, name, assetIds) {
  try {
    const { added, removed } = await libraryCollectionToggleAssets(collectionId, assetIds);
    showToast(
      removed
        ? t('catalog.collectionsRemovedFrom', { count: removed, name })
        : t('catalog.collectionsAdded', { count: added, name }),
      'success',
    );
  } catch (failure) {
    showToast(String(failure), 'error');
  }
}

export async function addAssetsToCollection(collectionId, name, assetIds) {
  try {
    const added = await libraryCollectionAddAssets(collectionId, assetIds);
    showToast(t('catalog.collectionsAdded', { count: added, name }), 'success');
    return true;
  } catch (failure) {
    showToast(String(failure), 'error');
    return false;
  }
}
