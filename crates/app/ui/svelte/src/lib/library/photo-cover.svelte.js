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
  libraryThumbnail,
  libraryThumbnailUrl,
  libraryPreviewLarge,
  libraryPreviewLargeUrl,
} from '../library-bridge.js';
import { resolveAssetIdByPath } from '../asset-by-path.js';

const TIERS = {
  grid: { load: (assetId) => libraryThumbnail(assetId, 'visible'), url: libraryThumbnailUrl },
  viewer: { load: libraryPreviewLarge, url: libraryPreviewLargeUrl },
};

const covers = new Map();
const settled = new Set();
const pending = new Set();
const state = $state({ revision: 0 });

// A caller that already knows the photo's asset (a favourite) gives it, and
// the path is not looked up.
async function assetIdFor(path, known) {
  if (known) covers.set(path, String(known));
  else if (!covers.has(path)) covers.set(path, (await resolveAssetIdByPath(path)) || null);
  return covers.get(path);
}

export async function ensurePhotoCover(path, tier = 'grid', assetId = null) {
  const key = `${tier}|${path}`;
  if (!path || !TIERS[tier] || settled.has(key) || pending.has(key)) return;
  pending.add(key);
  try {
    const id = await assetIdFor(path, assetId);
    if (id) await TIERS[tier].load(id);
    settled.add(key);
    state.revision += 1;
  } catch {
    covers.set(path, null);
  } finally {
    pending.delete(key);
  }
}

export function photoCoverUrl(path, tier = 'grid') {
  void state.revision;
  const assetId = covers.get(path);
  return assetId ? TIERS[tier]?.url(assetId) : null;
}
