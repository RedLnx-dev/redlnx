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

import { folderAccessMessage } from '../folder-access.js';
import { importListDir } from '../library-bridge.js';

const ROOT_KEY = '';

export const importBrowse = $state({
  entries: {},
  expanded: {},
  loading: {},
  error: '',
});

async function fetchInto(key, force = false) {
  if (importBrowse.loading[key] && !force) return;
  importBrowse.loading = { ...importBrowse.loading, [key]: true };
  try {
    const rows = await importListDir(key || null);
    importBrowse.entries = { ...importBrowse.entries, [key]: rows || [] };
    importBrowse.error = '';
  } catch (failure) {
    importBrowse.error = folderAccessMessage(failure);
    importBrowse.entries = { ...importBrowse.entries, [key]: [] };
  } finally {
    importBrowse.loading = { ...importBrowse.loading, [key]: false };
  }
}

export function loadRoots() {
  return fetchInto(ROOT_KEY);
}

export function rootEntries() {
  return importBrowse.entries[ROOT_KEY] || [];
}

export function rootsLoading() {
  return Boolean(importBrowse.loading[ROOT_KEY]);
}

export function toggleNode(path) {
  const open = !importBrowse.expanded[path];
  importBrowse.expanded = { ...importBrowse.expanded, [path]: open };
  if (open && !importBrowse.entries[path]) void fetchInto(path);
}

export function expandNode(path) {
  if (importBrowse.expanded[path]) return refreshNode(path);
  importBrowse.expanded = { ...importBrowse.expanded, [path]: true };
  return fetchInto(path, true);
}

export function refreshNode(path) {
  const key = path || ROOT_KEY;
  if (key !== ROOT_KEY && !(key in importBrowse.entries)) return Promise.resolve();
  return fetchInto(key, true);
}
