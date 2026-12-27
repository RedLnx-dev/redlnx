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

const requests = new WeakMap();

/// Ask the backend about the open develop and hand the answer to `apply`.
/// Requests share one order: the latest wins, and any intervening edit or photo
/// transition drops the answer (or its error), including navigation away and
/// back to the same path. Resolves to the answer, or null when dropped.
export async function requestOnEdit(bridge, request, apply) {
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
    apply(result);
    return result;
  } catch (error) {
    if (stale || requests.get(bridge) !== token) return null;
    throw error;
  } finally {
    unsubscribe();
    if (requests.get(bridge) === token) requests.delete(bridge);
  }
}
