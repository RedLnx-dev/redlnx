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

import { catalogCompact, catalogCompactEstimate, listen } from '../library-bridge.js';

// The catalog optimize: what the database could give back to the disk, and the
// rewrite that does it. Kept outside the panel so a closed drawer keeps the run.
export const catalogSpace = $state({
  checking: false,
  running: false,
  estimate: null,
  done: 0,
  total: 0,
  table: '',
  report: null,
  error: '',
});

export async function checkCatalogSpace() {
  catalogSpace.checking = true;
  catalogSpace.error = '';
  try {
    catalogSpace.estimate = await catalogCompactEstimate();
  } catch (failure) {
    catalogSpace.error = String(failure);
  } finally {
    catalogSpace.checking = false;
  }
}

export async function optimizeCatalog() {
  const tables = (catalogSpace.estimate?.tables ?? []).map((entry) => entry.table);
  if (!tables.length) return;
  catalogSpace.running = true;
  catalogSpace.error = '';
  catalogSpace.done = 0;
  catalogSpace.total = tables.length;
  const unlisten = listen('catalog-compact-progress', (event) => {
    catalogSpace.done = event.payload?.done ?? 0;
    catalogSpace.table = event.payload?.table ?? '';
  });
  try {
    catalogSpace.report = await catalogCompact(tables);
    catalogSpace.estimate = null;
  } catch (failure) {
    catalogSpace.error = String(failure);
  } finally {
    (await unlisten)?.();
    catalogSpace.running = false;
    catalogSpace.table = '';
  }
}
