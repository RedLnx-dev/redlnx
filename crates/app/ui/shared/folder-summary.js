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

import { invoke } from '../core/tauri.js';

let rows = null;
let inflight = null;
let scans = 0;

export function folderSummary() {
  if (inflight) return inflight;
  if (rows) return Promise.resolve(rows);
  inflight = invoke('library_folder_tree')
    .then((value) => {
      rows = value || [];
      scans += 1;
      inflight = null;
      return rows;
    })
    .catch((error) => {
      inflight = null;
      throw error;
    });
  return inflight;
}

/// Whether the next `folderSummary()` is answered without a new scan.
export function folderSummaryCached() {
  return rows !== null || inflight !== null;
}

/// How many scans have answered: a reader that follows the folders re-reads
/// when the count moves.
export function folderSummaryScans() {
  return scans;
}

export function invalidateFolderSummary() {
  rows = null;
}
