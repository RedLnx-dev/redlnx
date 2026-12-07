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

import { defaultMaskAdjustments, maskData, maskId, maskOwnName, maskType } from './masks.js';

export const MASK_COMBINATION_MODES = ['Add', 'Subtract', 'Intersect'];

/// The stack's rows. `parentId` and `index` place a row in its component list
/// (what moving and combining act on); `ownerId` is the row it shows under. A
/// group whose first component is an Add or Subtract group is the XMP mask
/// format's left fold of one mask's components: those show as one flat list.
export function flattenMasks(masks, parentId = null, depth = 0, mode = null, ownerId = parentId) {
  return masks.flatMap((mask, index) => {
    const id = maskId(mask);
    const data = maskData(mask);
    const fold = index === 0 && parentId != null && maskType(mask) === 'Combined' && isFoldMode(data.mode);
    if (fold) return flattenMasks(data.components, id, depth, data.mode, ownerId);
    const row = { mask, id, parentId, ownerId, depth, index, mode: index === 0 && parentId != null ? null : mode };
    return maskType(mask) === 'Combined'
      ? [row, ...flattenMasks(data.components, id, depth + 1, data.mode)]
      : [row];
  });
}

function isFoldMode(mode) {
  return mode === 'Add' || mode === 'Subtract';
}

/// The top-level mask holding `id`.
export function rootOf(masks, id) {
  return masks.find((mask) => maskId(mask) === id || (maskType(mask) === 'Combined' && findMask(maskData(mask).components, id))) ?? null;
}

/// Every id in `mask` and its components, with a fresh one from `fresh(id)`.
export function withFreshIds(mask, fresh) {
  const type = maskType(mask);
  const data = maskData(mask);
  const copy = { ...data, id: fresh(data.id) };
  if (type === 'Combined') copy.components = data.components.map((component) => withFreshIds(component, fresh));
  return { [type]: copy };
}

/// `copy` inserted right after the mask `id`, in the same list.
export function insertAfter(masks, id, copy) {
  const at = masks.findIndex((mask) => maskId(mask) === id);
  if (at >= 0) return [...masks.slice(0, at + 1), copy, ...masks.slice(at + 1)];
  return masks.map((mask) => maskType(mask) === 'Combined'
    ? { Combined: { ...maskData(mask), components: insertAfter(maskData(mask).components, id, copy) } }
    : mask);
}

/// The mask `id` replaced by `next`, wherever it sits.
export function replaceMask(masks, id, next) {
  return masks.map((mask) => {
    if (maskId(mask) === id) return next;
    return maskType(mask) === 'Combined'
      ? { Combined: { ...maskData(mask), components: replaceMask(maskData(mask).components, id, next) } }
      : mask;
  });
}

export function findMask(masks, id) {
  for (const mask of masks) {
    if (maskId(mask) === id) return mask;
    if (maskType(mask) === 'Combined') {
      const found = findMask(maskData(mask).components, id);
      if (found) return found;
    }
  }
  return null;
}

export function updateMaskList(masks, id, update) {
  return masks.map((mask) => {
    const type = maskType(mask);
    const data = maskData(mask);
    if (data.id === id) return { [type]: update(data) };
    return type === 'Combined'
      ? { Combined: { ...data, components: updateMaskList(data.components, id, update) } }
      : mask;
  });
}

export function updateMaskPath(masks, id, path, value) {
  return updateMaskList(masks, id, (data) => clonePath(data, path.split('.'), value));
}

function clonePath(value, keys, nextValue) {
  if (!keys.length) return nextValue;
  const [head, ...rest] = keys;
  return { ...value, [head]: clonePath(value?.[head], rest, nextValue) };
}

export function deleteMask(masks, id, top = true) {
  return masks.flatMap((mask) => {
    if (maskId(mask) === id) return [];
    if (maskType(mask) !== 'Combined') return [mask];
    const data = maskData(mask);
    const components = deleteMask(data.components, id, false);
    if (!components.length) return [];
    if (components.length === 1) {
      const survivor = components[0];
      return [{ [maskType(survivor)]: {
        ...maskData(survivor),
        ...(top && maskOwnName(mask) ? { name: data.name } : {}),
        enabled: data.enabled && maskData(survivor).enabled,
        adjustments: data.adjustments,
      } }];
    }
    return [{ Combined: { ...data, components } }];
  });
}

export function moveMask(masks, id, targetId) {
  const from = masks.findIndex((mask) => maskId(mask) === id);
  const to = masks.findIndex((mask) => maskId(mask) === targetId);
  if (from >= 0 && to >= 0) {
    if (from === to) return masks;
    const next = [...masks];
    const [mask] = next.splice(from, 1);
    next.splice(to, 0, mask);
    return next;
  }
  return masks.map((mask) => maskType(mask) === 'Combined'
    ? { Combined: { ...maskData(mask), components: moveMask(maskData(mask).components, id, targetId) } }
    : mask);
}

export function combineMask(masks, id, mode, component, newId) {
  if (!MASK_COMBINATION_MODES.includes(mode)) return masks;
  return masks.map((mask) => {
    const type = maskType(mask);
    const data = maskData(mask);
    if (data.id === id) {
      if (type === 'Combined' && data.mode === mode) {
        return { Combined: { ...data, components: [...data.components, component] } };
      }
      return { Combined: {
        id: newId,
        name: data.name,
        enabled: data.enabled,
        adjustments: data.adjustments,
        mode,
        components: [{ [type]: { ...data, enabled: true, adjustments: defaultMaskAdjustments() } }, component],
      } };
    }
    return type === 'Combined'
      ? { Combined: { ...data, components: combineMask(data.components, id, mode, component, newId) } }
      : mask;
  });
}
