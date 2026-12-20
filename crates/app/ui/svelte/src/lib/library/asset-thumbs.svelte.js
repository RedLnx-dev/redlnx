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
  libraryAssetAvailability,
  libraryPreviewLarge,
  libraryPreviewLargeUrl,
  libraryThumbnail,
  libraryThumbnailUrl,
  previewVariantId,
} from '../library-bridge.js';
import { setAssetAvailability } from './library-availability.svelte.js';

const pending = new Map();
// A failed thumbnail is asked again after this long, on its next request: a
// file on a volume that came back, or a pass that has since written it.
const FAILED_RETRY_MS = 60_000;
const failed = new Map();
const recentlyFailed = (key) => Date.now() - (failed.get(key) ?? -Infinity) < FAILED_RETRY_MS;
const revisionChecks = new Set();
let revision = $state(0);
let revisionFrame = null;

function thumbKey(assetId, variantId) {
  return variantId ? `${assetId}:${variantId}` : String(assetId);
}

// A burst of updates (a Mood set, a publish pass) re-reads the grid once per frame.
window.addEventListener('redlnx:library-preview-updated', (event) => {
  const id = String(event.detail?.assetId ?? '');
  const variantId = event.detail?.variantId ? String(event.detail.variantId) : null;
  failed.delete(thumbKey(id, variantId));
  scheduleRevision([() => true]);
});

function scheduleRevision(checks) {
  for (const check of checks) revisionChecks.add(check);
  if (revisionFrame !== null) return;
  revisionFrame = requestAnimationFrame(() => {
    revisionFrame = null;
    const shouldUpdate = [...revisionChecks].some((check) => check());
    revisionChecks.clear();
    if (shouldUpdate) revision += 1;
  });
}

// Past this device-pixel tile size (zoomed grid, 4K screen) a 360px thumbnail
// is visibly upscaled; the viewer tier takes over, loaded after the thumbnail
// so the grid never waits on it. Below it a first view would pay a RAW-side
// viewer backfill per tile for no visible gain.
const LARGE_FROM_PX = 640;
let tileDevicePx = $state(0);

export function setThumbnailTileSize(devicePx) {
  tileDevicePx = devicePx;
}

const wantsLarge = () => tileDevicePx > LARGE_FROM_PX;

export function assetThumbnailUrl(asset) {
  void revision;
  if (!asset?.asset_id) return null;
  const variantId = previewVariantId(asset);
  return (
    (wantsLarge() && libraryPreviewLargeUrl(asset.asset_id, variantId)) ||
    libraryThumbnailUrl(asset.asset_id, variantId)
  );
}

export async function requestAssetThumbnails(items, { isCurrent = () => true } = {}) {
  const wanted = [];
  for (const asset of items || []) {
    if (!asset?.path || !asset?.asset_id) continue;
    const id = String(asset.asset_id);
    const variantId = previewVariantId(asset);
    const key = thumbKey(id, variantId);
    if (
      libraryThumbnailUrl(id, variantId) &&
      !(wantsLarge() && !libraryPreviewLargeUrl(id, variantId))
    ) {
      continue;
    }
    if (recentlyFailed(key)) continue;
    const checks = pending.get(key);
    if (checks) {
      checks.add(isCurrent);
      continue;
    }
    pending.set(key, new Set([isCurrent]));
    wanted.push({ id, variantId, key });
  }
  if (!wanted.length) return;

  // The stored thumbnail does not read the original: the stat of every
  // original (a slow or sleeping disk) runs beside the thumbnails, not before.
  void libraryAssetAvailability([...new Set(wanted.map((item) => item.id))])
    .catch(() => [])
    .then(setAssetAvailability);
  await Promise.all(
    wanted.map(async ({ id, variantId, key }) => {
      const needed = () => [...(pending.get(key) || [])].some((check) => check());
      try {
        if (!needed()) return;
        if (!libraryThumbnailUrl(id, variantId)) {
          await libraryThumbnail(id, 'visible', needed, variantId);
          scheduleRevision(pending.get(key) || []);
        }
        // A tile scrolled away meanwhile is not worth a viewer-tier decode.
        const checks = [...(pending.get(key) || [])];
        if (wantsLarge() && checks.some((check) => check())) {
          await libraryPreviewLarge(id, 'background', needed, variantId).catch(() => {});
          scheduleRevision(checks);
        }
      } catch {
        failed.set(key, Date.now());
      } finally {
        pending.delete(key);
      }
    }),
  );
}
