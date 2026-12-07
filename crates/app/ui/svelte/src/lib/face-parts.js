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

import { invoke } from '../../core/tauri.js';

export const FACE_PARTS = ['face', 'skin', 'eyes', 'eyebrows', 'nose', 'mouth', 'hair'];
let latestSelection = null;
let latestContext = null;
let detection = null;

export function detectFaces() {
  return invoke('detect_faces');
}

/// The faces of the photo as `state` shows it, detected once per photo,
/// variant and geometry: the people strip remounts for every mask it shows.
/// Not kept while the photo opens, nor when the answer fails or is another
/// photo's.
export function detectFacesFor(state) {
  if (state?.loading) return detectFaces();
  const key = JSON.stringify([
    state?.photoPath, state?.activeVariantId, state?.adjustments?.lens_corrections ?? null,
    state?.adjustments?.transform ?? null,
  ]);
  if (detection?.key !== key) {
    const request = detectFaces();
    detection = { key, request };
    const forget = () => { if (detection?.request === request) detection = null; };
    request.then((result) => {
      if (result?.photoPath !== state?.photoPath || result?.maskOwner !== owner(state)) forget();
    }, forget);
  }
  return detection.request;
}

export function createFacePartSelection(options) {
  return invoke('create_face_part_selection', { options });
}

export function rememberFacePartSelection(selection, context) {
  latestSelection = selection;
  latestContext = context;
}

export function facePartSelectionFor(id, context) {
  return latestSelection?.maskId === id && latestContext?.before === context.before &&
    latestContext?.photoPath === context.photoPath && latestContext?.variantId === context.variantId &&
    latestContext?.lens === context.lens ? latestSelection : null;
}

function owner(state) {
  const variant = state?.photoVariants?.find((entry) => entry.variantId === state.activeVariantId);
  return variant && variant.kind !== 'master' ? variant.variantId : null;
}

export function facePartContext(state, activeId) {
  return {
    photoPath: state?.photoPath,
    variantId: state?.activeVariantId,
    owner: owner(state),
    before: state?.beforeAdjustments,
    lens: JSON.stringify(state?.adjustments?.lens_corrections),
    activeId,
  };
}

export function facePartContextIsCurrent(context, state, activeId, response = null) {
  return !state?.loading && !!context.photoPath && context.photoPath === state?.photoPath &&
    context.variantId === state?.activeVariantId && context.before === state?.beforeAdjustments &&
    context.lens === JSON.stringify(state?.adjustments?.lens_corrections) && context.activeId === activeId &&
    (!response || (response.photoPath === context.photoPath && response.maskOwner === context.owner));
}
