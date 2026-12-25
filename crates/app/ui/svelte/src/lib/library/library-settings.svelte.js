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

import { invoke } from '../library-bridge.js';

const AUTO_INDEX_KEY = 'redlnx.library.autoIndex';
const SHOW_BADGES_KEY = 'redlnx.library.showBadges';
const IMPORT_MODE_KEY = 'redlnx.library.import.mode';
const IMPORT_DESTINATION_KEY = 'redlnx.library.import.destination';
const IMPORT_COLLECTION_KEY = 'redlnx.library.import.collection';
const IMPORT_APPLY_STYLE_KEY = 'redlnx.library.import.applyStyle';
const IMPORT_IPTC_TEMPLATE_KEY = 'redlnx.library.import.iptcTemplate';
const FAVOURITES_COLLECTION_KEY = 'redlnx.library.favouritesCollection';
const TARGET_COLLECTION_KEY = 'redlnx.library.targetCollection';

const storedFlag = (key, fallback) => {
  const raw = localStorage.getItem(key);
  return raw === null ? fallback : raw === '1';
};

export const librarySettings = $state({
  autoIndex: storedFlag(AUTO_INDEX_KEY, false),
  showBadges: storedFlag(SHOW_BADGES_KEY, true),
  mediaWatcherEnabled: true,
  importMode: localStorage.getItem(IMPORT_MODE_KEY) || 'copy',
  importDestination: localStorage.getItem(IMPORT_DESTINATION_KEY) || '',
  importCollectionId: localStorage.getItem(IMPORT_COLLECTION_KEY) || '',
  importApplyStyleId: localStorage.getItem(IMPORT_APPLY_STYLE_KEY) || '',
  importIptcTemplate: localStorage.getItem(IMPORT_IPTC_TEMPLATE_KEY) || '',
  favouritesCollectionId: localStorage.getItem(FAVOURITES_COLLECTION_KEY) || '',
  targetCollectionId: localStorage.getItem(TARGET_COLLECTION_KEY) || '',
});

export function setFavouritesCollection(collectionId) {
  librarySettings.favouritesCollectionId = collectionId || '';
  localStorage.setItem(FAVOURITES_COLLECTION_KEY, librarySettings.favouritesCollectionId);
}

export function setTargetCollection(collectionId) {
  librarySettings.targetCollectionId = collectionId || '';
  localStorage.setItem(TARGET_COLLECTION_KEY, librarySettings.targetCollectionId);
}

export function setImportApplyStyle(styleId) {
  librarySettings.importApplyStyleId = styleId || '';
  localStorage.setItem(IMPORT_APPLY_STYLE_KEY, librarySettings.importApplyStyleId);
}

export function setImportIptcTemplate(name) {
  librarySettings.importIptcTemplate = name || '';
  localStorage.setItem(IMPORT_IPTC_TEMPLATE_KEY, librarySettings.importIptcTemplate);
}

export function setAutoIndex(on) {
  librarySettings.autoIndex = Boolean(on);
  localStorage.setItem(AUTO_INDEX_KEY, on ? '1' : '0');
}

export function setImportDefaults(mode, collectionId) {
  librarySettings.importMode = mode;
  librarySettings.importCollectionId = collectionId;
  localStorage.setItem(IMPORT_MODE_KEY, mode);
  localStorage.setItem(IMPORT_COLLECTION_KEY, collectionId);
}

export function setImportDestination(destination) {
  librarySettings.importDestination = destination || '';
  localStorage.setItem(IMPORT_DESTINATION_KEY, librarySettings.importDestination);
}

export function setShowBadges(on) {
  librarySettings.showBadges = Boolean(on);
  localStorage.setItem(SHOW_BADGES_KEY, on ? '1' : '0');
}

export async function loadMediaWatcherEnabled() {
  const settings = await invoke('get_runtime_settings');
  librarySettings.mediaWatcherEnabled = settings?.mediaWatcherEnabled !== false;
}

export async function setMediaWatcherEnabled(on) {
  const previous = librarySettings.mediaWatcherEnabled;
  librarySettings.mediaWatcherEnabled = Boolean(on);
  try {
    await invoke('set_media_watcher_enabled', { enabled: librarySettings.mediaWatcherEnabled });
  } catch (error) {
    librarySettings.mediaWatcherEnabled = previous;
    throw error;
  }
}
