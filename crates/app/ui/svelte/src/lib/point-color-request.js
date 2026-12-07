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

export function cancelPointColorRequest(bridge) {
  requests.delete(bridge);
}

// A sample belongs to one exact photo/edit/seam snapshot. The commit callback
// runs synchronously only while that snapshot is still current.
export async function requestPointColor(bridge, request, commit) {
  const snapshot = bridge.getState();
  if (!snapshot.adjustments || snapshot.loading) return null;
  const token = {};
  requests.set(bridge, token);
  let stale = false;
  const unsubscribe = bridge.subscribe((state) => {
    stale ||=
      state.photoPath !== snapshot.photoPath ||
      state.adjustments !== snapshot.adjustments ||
      state.lrSeamV1 !== snapshot.lrSeamV1 ||
      state.cropTool !== snapshot.cropTool ||
      state.loading;
  });
  try {
    const result = await request(snapshot);
    if (stale || requests.get(bridge) !== token) return null;
    commit(result, snapshot);
    return result;
  } catch (error) {
    if (stale || requests.get(bridge) !== token) return null;
    throw error;
  } finally {
    unsubscribe();
    if (requests.get(bridge) === token) requests.delete(bridge);
  }
}
