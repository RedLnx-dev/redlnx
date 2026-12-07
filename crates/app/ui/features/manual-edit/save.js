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
  failDevelopSave,
  finishDevelopSave,
  getState,
  setPhotoVariants,
  startDevelopSave,
} from './state.js';
import {
  listPhotoVariants,
  savePhotoVariant,
  saveXmpSidecar,
} from './api.js';
import { persistMasterDevelop } from './master-persistence.js';

export function currentDevelopSnapshot() {
  const state = getState();
  if (!state.photoPath || !state.adjustments) return null;
  return {
    photoPath: state.photoPath,
    adjustments: state.adjustments,
    activeVariantId: state.activeVariantId,
  };
}

let stacklessPath = null;

// The backend opens with this the error of a save whose photo or copy is gone.
const SAVE_TARGET_GONE = 'save target no longer exists';

async function resolveVariantId(activeVariantId, photoPath) {
  if (activeVariantId) return activeVariantId;
  // The variant list answers for the photo on screen; a photo left behind is
  // routed by the backend.
  if (stacklessPath === photoPath || getState().photoPath !== photoPath) return null;
  const rows = await listPhotoVariants().catch(() => []);
  if (!rows.length) {
    stacklessPath = photoPath;
    return null;
  }
  if (getState().photoPath !== photoPath) return null;
  setPhotoVariants(rows, null);
  return getState().activeVariantId;
}

export async function persistDevelopSnapshot(snapshot) {
  const { photoPath, adjustments } = snapshot;
  const activeVariantId = await resolveVariantId(snapshot.activeVariantId, photoPath);
  startDevelopSave(photoPath, activeVariantId);
  try {
    let result;
    if (activeVariantId) {
      // The master mirrors its XMP like a photo without copies: export and
      // other XMP readers read it. The backend ignores the flag for a copy.
      const record = await savePhotoVariant(activeVariantId, adjustments, photoPath, true);
      const current = getState();
      if (current.photoPath === photoPath && current.activeVariantId === activeVariantId) {
        setPhotoVariants(
          current.photoVariants.map((variant) =>
            variant.variantId === record.variantId ? record : variant,
          ),
          record.variantId,
        );
      }
      result = { kind: 'variant', record };
    } else {
      result = await persistMasterDevelop(adjustments, {
        saveXmpSidecar: (value) => saveXmpSidecar(value, photoPath),
      });
    }
    // The backend answers an empty path for a save the catalog kept and the
    // photo's folder refused.
    const xmpWritten = result.kind !== 'xmp' || Boolean(result.path);
    const stillCurrent = finishDevelopSave(adjustments, photoPath, activeVariantId, xmpWritten);
    window.dispatchEvent(
      new CustomEvent('redlnx:manual-edit-saved', {
        detail: { adjustments, photoPath },
      }),
    );
    return { ...result, stillCurrent };
  } catch (error) {
    // A save queued for a photo or copy deleted since has nothing left to
    // write: dropped, never retried or reported.
    if (getState().photoPath !== photoPath && String(error?.message ?? error).startsWith(SAVE_TARGET_GONE)) {
      console.warn('develop save dropped:', error);
      return { kind: 'gone', stillCurrent: false };
    }
    failDevelopSave(photoPath, activeVariantId, error);
    throw error;
  }
}
