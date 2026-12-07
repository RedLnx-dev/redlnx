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

import { GLIDE } from './glide-meta.js';

const requests = new WeakMap();

// Picker and Auto share ordering. Any intervening edit or photo transition
// invalidates the result, including navigation away and back to the same path.
export async function requestWhiteBalance(bridge, request) {
  const snapshot = bridge.getState();
  if (!snapshot.adjustments || snapshot.loading) return null;
  const token = {};
  requests.set(bridge, token);
  let stale = false;
  const unsubscribe = bridge.subscribe((state) => {
    stale ||= state.photoPath !== snapshot.photoPath
      || state.adjustments !== snapshot.adjustments
      || state.lrSeamV1 !== snapshot.lrSeamV1
      || state.loading;
  });
  try {
    const result = await request(snapshot);
    if (stale || requests.get(bridge) !== token) return null;
    if (result.solution) {
      // The automatic white comes with the develop's record of it; a picked one keeps the photo's.
      const record = result.record ? [['record', result.record]] : [];
      bridge.setAdjustmentsPaths(
        [['temperature', result.solution.temperature], ['tint', result.solution.tint], ...record],
        'white_balance', GLIDE,
      );
    }
    return result;
  } catch (error) {
    if (stale || requests.get(bridge) !== token) return null;
    throw error;
  } finally {
    unsubscribe();
    if (requests.get(bridge) === token) requests.delete(bridge);
  }
}
