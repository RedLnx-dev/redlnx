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

let current = {
  assets: {},
  context: [],
  anchorPath: '',
  editContext: {
    scope: null,
    anchorPath: '',
    seed: [],
    seedOffset: 0,
    seedEndOffset: 0,
    total: 0,
    totalKnown: false,
  },
};
const listeners = new Set();

function publish(change) {
  current = { ...current, ...change };
  for (const run of listeners) run(current);
}

// The row: a copy is selected on its own, never together with its original.
function keyOf(asset) {
  const id = asset?.variant_id ?? asset?.asset_id;
  return id === null || id === undefined ? '' : String(id);
}

export function subscribe(run) {
  listeners.add(run);
  run(current);
  return () => listeners.delete(run);
}

export function toggleAsset(asset) {
  const key = keyOf(asset);
  if (!key) return;
  const assets = { ...current.assets };
  if (key in assets) delete assets[key];
  else assets[key] = { ...asset };
  publish({ assets });
}

export function setAssetSelected(asset, on) {
  const key = keyOf(asset);
  if (!key || on === (key in current.assets)) return;
  const assets = { ...current.assets };
  if (on) assets[key] = { ...asset };
  else delete assets[key];
  publish({ assets });
}

export function selectAssets(list) {
  const assets = { ...current.assets };
  let changed = false;
  for (const asset of list || []) {
    const key = keyOf(asset);
    if (!key || key in assets) continue;
    assets[key] = { ...asset };
    changed = true;
  }
  if (changed) publish({ assets });
}

export function updateSelectedAssets(updated) {
  const assets = { ...current.assets };
  let changed = false;
  for (const asset of updated) {
    const key = keyOf(asset);
    if (!key || !(key in assets)) continue;
    assets[key] = { ...asset };
    changed = true;
  }
  if (changed) publish({ assets });
}

export function clearAssets() {
  if (Object.keys(current.assets).length === 0) return;
  publish({ assets: {} });
}

export function setEditContext(context, legacyAnchorPath) {
  const value = Array.isArray(context)
    ? {
        scope: { kind: 'selection', key: '' },
        anchorPath: legacyAnchorPath || '',
        seed: context,
        seedOffset: 0,
        seedEndOffset: context.length,
        total: context.length,
        totalKnown: true,
      }
    : context || {};
  const seed = Array.isArray(value.seed) ? value.seed.map((asset) => ({ ...asset })) : [];
  const editContext = {
    scope: value.scope ? { ...value.scope } : null,
    anchorPath: value.anchorPath || '',
    seed,
    seedOffset: Math.max(0, Number(value.seedOffset) || 0),
    seedEndOffset: Math.max(
      0,
      Number.isFinite(Number(value.seedEndOffset))
        ? Number(value.seedEndOffset)
        : (Number(value.seedOffset) || 0) + seed.length,
    ),
    total: Math.max(seed.length, Number(value.total) || 0),
    totalKnown: value.totalKnown ?? Number(value.total) > 0,
  };
  publish({
    context: seed,
    anchorPath: editContext.anchorPath,
    editContext,
  });
}
