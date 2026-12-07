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

import { basename } from '../../shared/path.js';
export const FILMSTRIP_PAGE_SIZE = 60;

export function isLiveFilmstripTarget(asset, session) {
  return asset.path === session.photoPath && (!asset.variant_id ||
    (session.activeVariantId ? asset.variant_id === session.activeVariantId :
      !asset.variant_kind || asset.variant_kind === 'master'));
}

// Selection scopes are already complete; paged scopes sort in the catalog.
export function sortFilmstripAssets(assets, sort) {
  if (!sort) return assets;
  const groups = new Map();
  for (const asset of assets) {
    const key = String(asset.asset_id);
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(asset);
  }
  const direction = sort.dir === 'asc' ? 1 : -1;
  const value = (asset) => sort.key === 'date' ? asset.capture_ts
    : sort.key === 'rating' ? Number(asset.rating || 0)
    : basename(asset.path);
  return [...groups.values()].sort((a, b) => {
    const first = value(a[0]);
    const second = value(b[0]);
    if (first == null || second == null) return first == null ? (second == null ? 0 : 1) : -1;
    return (typeof first === 'number' ? first - second
      : String(first).localeCompare(String(second), undefined, { numeric: true })) * direction;
  }).flat();
}

const ROOT_CONTAINERS = new Set(['home', 'users']);

export function isRootScopeKey(key) {
  const value = String(key ?? '')
    .replace(/\\/g, '/')
    .replace(/\/+$/, '');
  if (!value) return true;
  if (value.startsWith('//')) return value.slice(2).split('/').filter(Boolean).length < 3;
  const parts = value.split('/').filter(Boolean);
  const rest = /^[a-z]:$/i.test(parts[0] ?? '') ? parts.slice(1) : parts;
  if (!rest.length) return true;
  return rest.length <= 2 && ROOT_CONTAINERS.has(rest[0].toLowerCase());
}

export function isPagedScope(scope) {
  return Boolean(filmstripFacets(scope));
}

export function mergeFilmstripAssets(first, second) {
  const merged = new Map();
  for (const asset of [...first, ...second]) {
    merged.set(String(asset.variant_id || asset.asset_id), asset);
  }
  return [...merged.values()];
}

export const isFilmstripCopy = (asset) =>
  Boolean(asset?.variant_kind && asset.variant_kind !== 'master');

export const filmstripRowKey = (asset) => String(asset?.variant_id || asset?.asset_id || '');

// The row you are on, not the photo: several rows share one path, so a search
// by path always lands on the first of the stack and the arrows stall there.
// `key` is the row an arrow asked for, held until the store catches up: a copy
// switch and a photo open both settle later, and the store read meanwhile
// still names the previous row.
export function filmstripRowIndex(rows, { key, path, openPath, variantId }) {
  const byKey = key
    ? rows.findIndex((row) => filmstripRowKey(row) === key && row.path === path)
    : -1;
  if (byKey >= 0) return byKey;
  const byVariant = variantId && openPath === path
    ? rows.findIndex((row) => row.variant_id === variantId)
    : -1;
  if (byVariant >= 0) return byVariant;
  const master = rows.findIndex((row) => row.path === path && !isFilmstripCopy(row));
  return master >= 0 ? master : rows.findIndex((row) => row.path === path);
}

// The rows on either side of a photo, past its own virtual copies: they share
// its path, and prefetching them would fetch the photo already open.
export function filmstripNeighbours(rows, path, radius = 1) {
  const seen = new Set();
  const photos = rows.filter((row) => {
    if (!row.path || seen.has(row.path)) return false;
    seen.add(row.path);
    return true;
  });
  const index = photos.findIndex((row) => row.path === path);
  if (index < 0) return null;
  return Array.from({ length: radius }, (_, step) => [
    photos[index + step + 1], photos[index - step - 1],
  ]).flat();
}

// A virtual copy is a row of its photo, not a photo: it does not take a
// number of its own (it shows its name instead), so the photos after it keep
// counting 7, 8 and not 8, 9.
export function reuseFilmstripCells(loaded, offset, include, previous = []) {
  const cells = [];
  let copies = 0;
  for (const [index, asset] of loaded.entries()) {
    const copy = isFilmstripCopy(asset);
    if (copy) copies += 1;
    if (!include(asset)) continue;
    const n = offset + index + 1 - copies;
    const before = previous[cells.length];
    cells.push(before?.asset === asset && before.n === n ? before : { asset, n });
  }
  return cells;
}

export function reuseFilmstripGroups(cells, previous = []) {
  const groups = cells.reduce((out, cell) => {
    const last = out.at(-1);
    if (last && last.assetId === cell.asset.asset_id) last.rows.push(cell);
    else out.push({ assetId: cell.asset.asset_id, rows: [cell] });
    return out;
  }, []);
  return groups.map((group, groupIndex) => {
    const before = previous[groupIndex];
    return before?.rows.length === group.rows.length &&
      before.rows.every((row, index) => row === group.rows[index])
      ? before
      : group;
  });
}

export function filmstripFacets(scope) {
  if (scope?.kind === 'folder') return { folder_exact: scope.key };
  if (scope?.kind === 'folder-tree') return { folder: scope.key };
  if (scope?.kind === 'collection') return scope.direct
    ? { collection_exact: scope.key } : { collection_id: scope.key };
  return null;
}

export function filmstripPageRequest(direction, state, pageSize = FILMSTRIP_PAGE_SIZE) {
  if (!state.scope || state.scope.kind === 'selection') return null;
  const before = direction === 'before';
  const limit = before ? Math.min(pageSize, state.beforeOffset) : pageSize;
  const offset = before
    ? Math.max(0, state.beforeOffset - limit)
    : state.afterOffset;
  if (!limit || (!before && state.totalKnown && offset >= state.total)) return null;
  return { before, limit, offset };
}
