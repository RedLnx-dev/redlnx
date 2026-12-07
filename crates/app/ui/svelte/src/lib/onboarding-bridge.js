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

import { invoke, listen } from '../../core/tauri.js';

export { core, coreStore } from './store-bridge.js';
export { invoke, listen };

export { t } from './i18n.js';
export { showToast } from '../../shared/toast.js';
export { pickStyleImportFiles, importStyleFiles } from './styles-bridge.js';
export { navigateTo } from './shell-bridge.js';
export { ONBOARDING_OPEN_EVENT, reopenOnboarding } from './onboarding-events.js';

export { createEmptyWizardState, mergeSavedProfile } from '../../features/wizard/index.js';

export const userProfileStatus = () => invoke('user_profile_status');
export const loadUserProfile = () => invoke('load_user_profile');
export const completeWizard = (skipped, profile) =>
  invoke('complete_wizard', { request: { skipped, profile } });

export const selectCatalogFile = () => invoke('select_catalog_file');
export const selectFolders = () => invoke('select_folders');
export const addFoldersInPlace = (paths) => invoke('library_import_paths', { paths });
export { openImport } from './library/library-ingress.svelte.js';
