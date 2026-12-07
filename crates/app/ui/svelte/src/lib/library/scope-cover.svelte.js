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

import { librarySearch, libraryThumbnail, libraryThumbnailUrl } from '../library-bridge.js';

const FACETS = { folder: 'folder', collection: 'collection_id' };
const STRIP_LIMIT = 4;
const STORE_KEY = 'redlnx.library.scope-covers';
const STORE_CAP = 64;

const covers = new Map();
const pending = new Set();
const revalidated = new Set();
const state = $state({ revision: 0 });

const slot = (kind, key) => `${kind}|${key}`;

function readStored() {
  try {
    const parsed = JSON.parse(localStorage.getItem(STORE_KEY) || '{}');
    return parsed && typeof parsed === 'object' ? parsed : {};
  } catch {
    return {};
  }
}

function persist() {
  try {
    const entries = [...covers.entries()].slice(-STORE_CAP);
    localStorage.setItem(STORE_KEY, JSON.stringify(Object.fromEntries(entries)));
  } catch {
    void 0;
  }
}

for (const [id, items] of Object.entries(readStored())) {
  if (Array.isArray(items)) covers.set(id, items);
}

function withPinnedFirst(items, pinnedAssetId) {
  const pinned = items.find((item) => item.assetId === pinnedAssetId);
  return [
    pinned || { assetId: pinnedAssetId, path: null },
    ...items.filter((item) => item.assetId !== pinnedAssetId),
  ];
}

async function resolveScope(kind, key, pinnedAssetId) {
  const response = await librarySearch('', { [FACETS[kind]]: key }, STRIP_LIMIT);
  const found = (response?.hits || [])
    .filter((hit) => hit?.asset_id)
    .map((hit) => ({ assetId: hit.asset_id, path: hit.path }));
  return pinnedAssetId ? withPinnedFirst(found, pinnedAssetId) : found;
}

const sameItems = (a, b) =>
  a.length === b.length && a.every((item, index) => item.assetId === b[index]?.assetId);

export async function ensureScopeCover(kind, key, pinnedAssetId = null, knownItems = null) {
  const id = slot(kind, key);
  if (!key || !FACETS[kind] || pending.has(id)) return;
  if (Array.isArray(knownItems)) {
    const items = (pinnedAssetId ? withPinnedFirst(knownItems, pinnedAssetId) : knownItems).slice(
      0,
      STRIP_LIMIT,
    );
    if (!sameItems(items, covers.get(id) || [])) {
      covers.set(id, items);
      persist();
      state.revision += 1;
    }
    revalidated.add(id);
    pending.add(id);
    try {
      await warmThumbnails(items);
    } catch {
      void 0;
    } finally {
      pending.delete(id);
    }
    return;
  }
  if (covers.has(id)) {
    const items = covers.get(id);
    if (!revalidated.has(id)) {
      revalidated.add(id);
      void revalidateScope(kind, key, pinnedAssetId, id);
    }
    pending.add(id);
    try {
      await warmThumbnails(items);
    } catch {
      void 0;
    } finally {
      pending.delete(id);
    }
    return;
  }
  revalidated.add(id);
  pending.add(id);
  try {
    const items = await resolveScope(kind, key, pinnedAssetId);
    covers.set(id, items);
    persist();
    await warmThumbnails(items);
  } catch {
    covers.set(id, []);
  } finally {
    pending.delete(id);
  }
}

async function revalidateScope(kind, key, pinnedAssetId, id) {
  try {
    const items = await resolveScope(kind, key, pinnedAssetId);
    if (sameItems(items, covers.get(id) || [])) return;
    covers.set(id, items);
    persist();
    await warmThumbnails(items);
  } catch {
    void 0;
  }
}

function warmThumbnails(items, priority = 'visible') {
  return Promise.all(
    (items || []).map((item) =>
      libraryThumbnail(item.assetId, priority).then((url) => {
        state.revision += 1;
        return url;
      }),
    ),
  );
}

export async function warmScopeCovers() {
  const all = [...covers.values()].flat();
  try {
    await warmThumbnails(all, 'background');
  } catch {
    void 0;
  }
}

export function invalidateScopeCover(kind, key, pinnedAssetId = null) {
  const id = slot(kind, key);
  revalidated.delete(id);
  if (!covers.delete(id)) return;
  persist();
  state.revision += 1;
  void ensureScopeCover(kind, key, pinnedAssetId);
}

export function pinScopeCover(kind, key, assetId = null) {
  const id = slot(kind, key);
  revalidated.delete(id);
  if (!assetId) {
    covers.delete(id);
    persist();
    state.revision += 1;
    void ensureScopeCover(kind, key);
    return;
  }
  const items = withPinnedFirst(covers.get(id) || [], assetId).slice(0, STRIP_LIMIT);
  covers.set(id, items);
  persist();
  state.revision += 1;
  revalidated.add(id);
  void revalidateScope(kind, key, assetId, id);
}

function revalidateNamedScope(kind, key, pinnedAssetId = null) {
  const id = slot(kind, key);
  revalidated.delete(id);
  if (!covers.has(id)) return;
  revalidated.add(id);
  void revalidateScope(kind, key, pinnedAssetId, id);
}

function normalizedPath(path) {
  return String(path || '')
    .replaceAll('\\', '/')
    .replace(/\/$/, '')
    .toLocaleLowerCase();
}

function pathsOverlap(left, right) {
  const a = normalizedPath(left);
  const b = normalizedPath(right);
  return Boolean(a && b && (a === b || a.startsWith(`${b}/`) || b.startsWith(`${a}/`)));
}

export function invalidateScopeCovers(payload) {
  const namedFolderPaths = [...new Set(payload?.folderPaths || [])].filter(Boolean);
  const collectionIds = [...new Set(payload?.collectionIds || [])].filter(Boolean);
  if (!namedFolderPaths.length && !collectionIds.length) {
    revalidated.clear();
    return;
  }
  const folderPaths = new Set(namedFolderPaths);
  for (const id of covers.keys()) {
    if (!id.startsWith('folder|')) continue;
    const path = id.slice('folder|'.length);
    if (namedFolderPaths.some((named) => pathsOverlap(path, named))) folderPaths.add(path);
  }
  for (const path of folderPaths) revalidateNamedScope('folder', path);
  const pinnedAssetId =
    payload?.kind === 'collection-cover-set' ? payload.assetIds?.[0] || null : null;
  for (const id of collectionIds) revalidateNamedScope('collection', id, pinnedAssetId);
}

export function scopeCoverUrl(kind, key) {
  void state.revision;
  const first = (covers.get(slot(kind, key)) || [])[0];
  return first ? libraryThumbnailUrl(first.assetId) : null;
}

/// The photo behind the cover, for a caller that shows it larger than a
/// thumbnail; null until the scope resolved, or while only its pin is known.
export function scopeCoverPhoto(kind, key) {
  void state.revision;
  const first = (covers.get(slot(kind, key)) || [])[0];
  return first?.path ? first : null;
}

// Search hits are rows: a photo with virtual copies repeats its path, which
// keys the strip, and stored covers may predate this.
export function scopeStrip(kind, key) {
  void state.revision;
  const items = covers.get(slot(kind, key)) || [];
  return items
    .filter((item, index) => items.findIndex((other) => other.path === item.path) === index)
    .slice(1)
    .map((item) => ({ ...item, url: libraryThumbnailUrl(item.assetId) }))
    .filter((item) => item.url && item.path);
}

export const ensureCollectionCover = (card) =>
  ensureScopeCover(
    'collection',
    card?.id,
    card?.cover_asset_id,
    (card?.preview_asset_ids || []).map((assetId, index) => ({
      assetId,
      path: card?.preview_paths?.[index] || null,
    })),
  );
