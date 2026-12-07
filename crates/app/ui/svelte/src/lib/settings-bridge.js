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

export { coreStore } from './store-bridge.js';
export { invoke, listen };

export {
  visibleEngineIds,
  defaultEnginePriority,
  normalizeEnginePriority,
  engineStatus,
  formatInstallProgress,
  normalizeSettingsObject,
  runtimeSettingsPayload,
  applyTheme,
  persistSettings,
  openPath,
} from '../../features/settings/index.js';
export {
  isWindowsSystem,
  isMacSystem,
  isLinuxSystem,
  engineDisplayName,
  normalizeTheme,
  themeParts,
  joinTheme,
  linuxVulkanPackageHint,
} from '../../features/settings/helpers.js';
export { ENGINE_DEFINITIONS, DEFAULT_SETTINGS, SUPPORTED_THEMES } from '../../features/settings/constants.js';
export {
  JOB_POLICY_MODES,
  formatJobStage,
  jobPolicyMode,
  withJobPolicyMode,
} from '../../features/settings/job-policy.js';
export {
  readNativeTitleBarEnabled,
  supportsNativeTitleBarSetting,
  writeNativeTitleBarEnabled,
} from '../../features/settings/native-title-bar.js';
export { showToast } from '../../shared/toast.js';
export { setFooterStatus } from '../../shared/status.js';
export { t } from './i18n.js';
export { setLanguage, applyTranslations } from '../../i18n/index.js';
export { reopenOnboarding } from './onboarding-events.js';

import { state } from '../../core/state.js';
import {
  normalizeSettingsObject,
  normalizeEnginePriority,
  runtimeSettingsPayload,
  applyTheme,
  persistSettings,
} from '../../features/settings/index.js';

export function seedSettings(raw) {
  state.settings = normalizeSettingsObject({ ...state.settings, ...(raw || {}) });
  persistSettings();
  return state.settings;
}

export async function writeSettings(patch) {
  state.settings = normalizeSettingsObject({ ...state.settings, ...(patch || {}) });
  if (patch && 'theme' in patch) applyTheme(state.settings.theme);
  persistSettings();
  const synced = await invoke('update_runtime_settings', { settings: runtimeSettingsPayload() });
  state.settings = normalizeSettingsObject(synced);
  persistSettings();
  if (state.settings.theme) applyTheme(state.settings.theme);
  return state.settings;
}

export const writeEnginePriority = (priority) => writeSettings({ device: 'custom', enginePriority: priority });

export function preferEngine(priority, engine, systemInfo) {
  if (!engine || engine === 'cpu') return normalizeEnginePriority(priority, systemInfo);
  const rest = normalizeEnginePriority(priority, systemInfo).filter((item) => item !== 'cpu' && item !== engine);
  return normalizeEnginePriority([engine, ...rest], systemInfo);
}

export function getDisplayCm() {
  try {
    return localStorage.getItem('redlnx.displayCm') === '1';
  } catch (_) {
    return false;
  }
}

export function setDisplayCmFlag(on) {
  try {
    localStorage.setItem('redlnx.displayCm', on ? '1' : '0');
  } catch (_) {
    void 0;
  }
  import('../../features/manual-edit/state.js').then((m) => m.setDisplayCm(on)).catch(() => {});
}
