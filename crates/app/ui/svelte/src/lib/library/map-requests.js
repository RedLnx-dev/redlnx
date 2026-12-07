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

import { libraryMapExtent, libraryMapAssets, libraryMapMembers } from '../library-bridge.js';

// Queues survive view teardown; each command keeps only the newest waiting read.
const queues = {
  extent: { running: false, pending: null },
  viewport: { running: false, pending: null },
  members: { running: false, pending: null },
};

function enqueue(queue, owner, read) {
  queue.pending?.resolve(null);
  return new Promise((resolve, reject) => {
    queue.pending = { owner, read, resolve, reject };
    void drain(queue);
  });
}

async function drain(queue) {
  if (queue.running) return;
  queue.running = true;
  while (queue.pending) {
    const job = queue.pending;
    queue.pending = null;
    try { job.resolve(await job.read()); }
    catch (failure) { job.reject(failure); }
  }
  queue.running = false;
}

export function cancelMapReads(owner) {
  for (const queue of Object.values(queues)) {
    if (queue.pending?.owner !== owner) continue;
    queue.pending.resolve(null);
    queue.pending = null;
  }
}

export const requestMapExtent = (owner, { text, facets, smartId }) =>
  enqueue(queues.extent, owner, () => libraryMapExtent(text, facets, smartId));
export const requestMapViewport = (owner, scopeId, bounds, zoom) =>
  enqueue(queues.viewport, owner, () => libraryMapAssets(scopeId, bounds, zoom));
export const requestMapMembers = (owner, scopeId, bounds, offset, limit) =>
  enqueue(queues.members, owner, () => libraryMapMembers(scopeId, bounds, offset, limit));
