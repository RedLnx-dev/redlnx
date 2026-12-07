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

// Card-menu actions of a browse scope (folder or collection, which differ only
// in the search facet): resolve the scope to paths and hand them to the
// cull/batch surfaces. Each call returns {paths} or {error}; the caller shows
// the error.

import { librarySearch } from '../library-bridge.js';
import { navigateTo } from '../shell-bridge.js';

const FACETS = { folder: 'folder', collection: 'collection_id' };
const BATCH_KINDS = new Set(['raw', 'dng']);
const SCOPE_PAGE = 1000;
// Never send a partial folder/collection to assist or render a catalog-sized proposal list.
const CULL_SCOPE_MAX = 5000;

async function scopePaths(kind, key, maxHits = Infinity) {
  const facets = { [FACETS[kind]]: key };
  const hits = [];
  for (;;) {
    const limit = Math.min(SCOPE_PAGE, maxHits - hits.length + 1);
    const response = await librarySearch('', facets, limit, null, hits.length);
    const page = response?.hits || [];
    if (hits.length + page.length > maxHits) return null;
    hits.push(...page);
    if (page.length < limit) return hits;
  }
}

const batchAssets = (assets) => assets.filter((asset) => BATCH_KINDS.has(asset.kind));

// The scope query already resolved every asset id; dropping them here would
// force the batch surfaces to search the catalog back path by path.
export function assetIdsByPath(assets) {
  return Object.fromEntries(
    (assets || [])
      .filter((asset) => asset?.path && asset?.asset_id)
      .map((asset) => [asset.path, String(asset.asset_id)]),
  );
}

function openBatch(assets, label) {
  if (!assets.length) return { error: 'batchNoRaw' };
  const paths = assets.map((asset) => asset.path);
  window.dispatchEvent(
    new CustomEvent('redlnx:styles-open-apply', {
      detail: { paths, assetIds: assetIdsByPath(assets), label },
    }),
  );
  navigateTo('packs');
  return { paths };
}

export const scopeAssets = (kind, key) => scopePaths(kind, key);

export async function cullTargets(kind, key) {
  const hits = await scopePaths(kind, key, CULL_SCOPE_MAX);
  if (!hits) return { error: 'cullAssistScopeTooLarge' };
  const paths = hits.map((hit) => hit.path);
  return paths.length ? { paths } : { error: 'cullAssistNoTargets' };
}

export async function sendToBatch(kind, key, label) {
  return openBatch(batchAssets(await scopePaths(kind, key)), label);
}

export function sendAssetsToBatch(assets, label) {
  return openBatch(batchAssets(assets), label);
}
