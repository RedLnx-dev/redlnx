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

import {
  getStoredValue,
  setStoredValue,
  SETTINGS_STORAGE_KEY
} from '../../core/storage.js';
import { notify, state } from '../../core/state.js';
import { invoke } from '../../core/tauri.js';
import { showToast } from '../../shared/toast.js';
import { revealPath } from '../../shared/reveal-path.js';
import { normalizeLanguage, t } from '../../i18n/index.js';
import { syncA11yFromSettings } from '../a11y.js';
import { applyAppearance } from '../appearance.js';
import { DEFAULT_SETTINGS } from './constants.js';
import { engineFacts } from './engine-facts.js';
import {
  normalizeTheme,
  themeParts,
  normalizeDevice,
  isWindowsSystem,
  isMacSystem
} from './helpers.js';



let lastSystemInfo = {};
let lastRuntimeStatus = {};



export function visibleEngineIds(systemInfo = lastSystemInfo, runtimeStatus = lastRuntimeStatus) {
  // On macOS "vulkan" is ONNX Runtime WebGPU on Dawn's Metal backend and
  // "metal" is CoreML.
  if (isMacSystem(systemInfo)) return ['vulkan', 'metal', 'cpu'];
  // The runtime status lists CUDA only where it can run (an NVIDIA GPU) or is
  // on disk; before the status arrives it stays.
  const engines = Array.isArray(runtimeStatus?.engines) ? runtimeStatus.engines : null;
  const cuda = !engines || engines.some((entry) => entry.engine === 'cuda') ? ['cuda'] : [];
  // Vulkan comes before DirectML on Windows so non-NVIDIA machines use
  // the installed WebGPU/Dawn runtime instead of the often-slower DirectML path.
  if (isWindowsSystem(systemInfo)) return [...cuda, 'ncnn-vulkan', 'vulkan', 'directml', 'cpu'];
  if (String(systemInfo.os || '').trim()) return [...cuda, 'ncnn-vulkan', 'rocm', 'migraphx', 'vulkan', 'cpu'];
  return [...cuda, 'ncnn-vulkan', 'rocm', 'migraphx', 'vulkan', 'directml', 'metal', 'cpu'];
}

export function defaultEnginePriority(systemInfo = lastSystemInfo) {
  // macOS runs one fixed order, as in the Rust `default_engine_priority`.
  if (isMacSystem(systemInfo)) return ['vulkan', 'cpu'];
  return visibleEngineIds(systemInfo);
}

export function normalizeEnginePriority(priority, systemInfo = lastSystemInfo) {
  const visible = visibleEngineIds(systemInfo);
  let source = Array.isArray(priority) && priority.length > 0 ? priority : DEFAULT_SETTINGS.enginePriority;
  if (
    isLegacyWindowsDefaultPriority(source, systemInfo)
    || isLegacyLinuxDefaultPriority(source, systemInfo)
    || isLegacyMacDefaultPriority(source, systemInfo)
  ) {
    source = defaultEnginePriority(systemInfo);
  }
  const next = [];

  for (const item of source) {
    const engine = String(item || '').trim().toLowerCase();
    if (engine && engine !== 'cpu' && visible.includes(engine) && !next.includes(engine)) {
      next.push(engine);
    }
  }

  next.push('cpu');
  return next;
}

const MIB = 1048576;

export function formatInstallProgress(payload = {}) {
  const total = Number(payload.total) || 0;
  const bytes = Number(payload.bytes) || 0;
  const rate = Number(payload.bytesPerSecond) || 0;
  const pct = total > 0 ? Math.round((bytes / total) * 100) : 0;
  const size = total > 0
    ? `${(bytes / MIB).toFixed(0)} / ${(total / MIB).toFixed(0)} MB`
    : '';
  const speed = rate > 0 ? `${(rate / MIB).toFixed(1)} MB/s` : '';
  return {
    pct,
    indeterminate: total === 0,
    phase: payload.phase || '',
    artifact: payload.artifact || '',
    packageIndex: payload.packageIndex || 0,
    packageCount: payload.packageCount || 0,
    text: [payload.artifact, size, size && `(${pct}%)`, speed].filter(Boolean).join(' '),
  };
}

export function engineEntry(engine, runtimeStatus = lastRuntimeStatus) {
  const engines = Array.isArray(runtimeStatus.engines) ? runtimeStatus.engines : [];
  return engines.find((entry) => entry.engine === engine) || null;
}

export function engineStatus(engine, runtimeStatus = lastRuntimeStatus) {
  const facts = engineFacts(engineEntry(engine, runtimeStatus));
  return {
    ready: facts.ready,
    selectable: facts.selectable,
    tone: facts.tone,
    label: t(facts.labelKey),
    reason: facts.reason,
  };
}

function isLegacyLinuxDefaultPriority(priority, systemInfo = lastSystemInfo) {
  if (String(systemInfo.os || '').trim().toLowerCase() !== 'linux') return false;
  if (!Array.isArray(priority) || priority.length !== 2) return false;
  return priority[0] === 'cuda' && priority[1] === 'cpu';
}

function isLegacyWindowsDefaultPriority(priority, systemInfo = lastSystemInfo) {
  if (!isWindowsSystem(systemInfo)) return false;
  if (!Array.isArray(priority) || priority.length !== 3) return false;
  return priority[0] === 'cuda' && priority[1] === 'directml' && priority[2] === 'cpu';
}

function isLegacyMacDefaultPriority(priority, systemInfo = lastSystemInfo) {
  if (!isMacSystem(systemInfo)) return false;
  if (!Array.isArray(priority) || priority.length !== 3) return false;
  return priority[0] === 'ncnn-vulkan' && priority[1] === 'metal' && priority[2] === 'cpu';
}

export function normalizeSettingsObject(next = {}) {
  return {
    ...DEFAULT_SETTINGS,
    ...next,
    device: normalizeDevice(next.device),
    enginePriority: normalizeEnginePriority(next.enginePriority),
    batchSize: Number.isFinite(next.batchSize) ? Math.max(1, Math.min(128, next.batchSize)) : DEFAULT_SETTINGS.batchSize,
    workers: Number.isFinite(next.workers) ? Math.max(0, Math.min(64, next.workers)) : DEFAULT_SETTINGS.workers,
    hddSafe: typeof next.hddSafe === 'boolean' ? next.hddSafe : DEFAULT_SETTINGS.hddSafe,
    memoryPercent: Number.isInteger(next.memoryPercent) && next.memoryPercent >= 10 && next.memoryPercent <= 100
      ? next.memoryPercent
      : DEFAULT_SETTINGS.memoryPercent,
    theme: normalizeTheme(next.theme),
    appIcon: ['dark', 'light', 'red'].includes(next.appIcon) ? next.appIcon : DEFAULT_SETTINGS.appIcon,
    language: normalizeLanguage(next.language),
    mediaWatcherEnabled: typeof next.mediaWatcherEnabled === 'boolean'
      ? next.mediaWatcherEnabled
      : DEFAULT_SETTINGS.mediaWatcherEnabled,
    suppressedMediaDevices: Array.isArray(next.suppressedMediaDevices)
      ? [...new Set(next.suppressedMediaDevices.map((value) => String(value || '').trim()).filter(Boolean))].sort()
      : DEFAULT_SETTINGS.suppressedMediaDevices,
    a11yContrastHigh: typeof next.a11yContrastHigh === 'boolean'
      ? next.a11yContrastHigh
      : DEFAULT_SETTINGS.a11yContrastHigh,
    a11yUiScale: [90, 100, 110, 125].includes(Number(next.a11yUiScale))
      ? Number(next.a11yUiScale)
      : DEFAULT_SETTINGS.a11yUiScale,
    a11yColorblind: typeof next.a11yColorblind === 'boolean'
      ? next.a11yColorblind
      : DEFAULT_SETTINGS.a11yColorblind,
    aiDenoiseModel: ['tree_net', 'ansel', 'raw_nind'].includes(next.aiDenoiseModel) ? next.aiDenoiseModel : DEFAULT_SETTINGS.aiDenoiseModel,
    subjectModel: ['auto', 'general', 'lite'].includes(next.subjectModel)
      ? next.subjectModel
      : DEFAULT_SETTINGS.subjectModel,
    embeddingModel: ['siglip', 'gemma'].includes(next.embeddingModel)
      ? next.embeddingModel
      : DEFAULT_SETTINGS.embeddingModel,
    faceModel: ['r50', 'sface'].includes(next.faceModel) ? next.faceModel : DEFAULT_SETTINGS.faceModel,
    trashMovedOriginals: next.trashMovedOriginals === true,
    secureTransfers: next.secureTransfers === true,
    collateralPlacement: ['beside-photos', 'app-only'].includes(next.collateralPlacement)
      ? next.collateralPlacement
      : DEFAULT_SETTINGS.collateralPlacement,
    indexGps: typeof next.indexGps === 'boolean' ? next.indexGps : DEFAULT_SETTINGS.indexGps,
    allowOnlineMaps: next.allowOnlineMaps === true,
    exportIdentityMetadata: typeof next.exportIdentityMetadata === 'boolean'
      ? next.exportIdentityMetadata
      : DEFAULT_SETTINGS.exportIdentityMetadata,
    proxyUrl: typeof next.proxyUrl === 'string' ? next.proxyUrl.trim() : DEFAULT_SETTINGS.proxyUrl,
    proxyUsername: typeof next.proxyUsername === 'string' ? next.proxyUsername.trim() : DEFAULT_SETTINGS.proxyUsername,
    proxyPassword: typeof next.proxyPassword === 'string' ? next.proxyPassword : DEFAULT_SETTINGS.proxyPassword
  };
}

export function runtimeSettingsPayload() {
  return {
    device: state.settings.device,
    enginePriority: normalizeEnginePriority(state.settings.enginePriority),
    batchSize: state.settings.batchSize,
    workers: state.settings.workers,
    hddSafe: state.settings.hddSafe,
    memoryPercent: state.settings.memoryPercent,
    theme: state.settings.theme,
    appIcon: state.settings.appIcon,
    language: state.settings.language,
    mediaWatcherEnabled: state.settings.mediaWatcherEnabled,
    suppressedMediaDevices: state.settings.suppressedMediaDevices,
    a11yContrastHigh: state.settings.a11yContrastHigh,
    a11yUiScale: state.settings.a11yUiScale,
    a11yColorblind: state.settings.a11yColorblind,
    aiDenoiseModel: state.settings.aiDenoiseModel,
    subjectModel: state.settings.subjectModel,
    embeddingModel: state.settings.embeddingModel,
    faceModel: state.settings.faceModel,
    collateralPlacement: state.settings.collateralPlacement,
    trashMovedOriginals: state.settings.trashMovedOriginals,
    secureTransfers: state.settings.secureTransfers,
    indexGps: state.settings.indexGps,
    allowOnlineMaps: state.settings.allowOnlineMaps,
    exportIdentityMetadata: state.settings.exportIdentityMetadata,
    proxyUrl: state.settings.proxyUrl,
    proxyUsername: state.settings.proxyUsername,
    proxyPassword: state.settings.proxyPassword
  };
}

function applySettings(next) {
  state.settings = normalizeSettingsObject({ ...state.settings, ...next });
}

export function loadStoredSettings() {
  try {
    const raw = getStoredValue(SETTINGS_STORAGE_KEY);
    if (!raw) return false;

    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') return false;

    applySettings(parsed);
    return true;
  } catch (error) {
    console.warn('Unable to restore settings from localStorage:', error);
    return false;
  }
}

export function persistSettings() {
  try {
    setStoredValue(SETTINGS_STORAGE_KEY, JSON.stringify(state.settings));
  } catch (error) {
    console.warn('Unable to persist settings:', error);
  }
}

export function applyTheme(theme = state.settings.theme) {
  const resolvedTheme = normalizeTheme(theme);
  state.settings.theme = resolvedTheme;
  notify();
  const { id, scheme } = themeParts(resolvedTheme);
  document.documentElement.dataset.theme = id;
  document.documentElement.dataset.scheme = scheme;
  applyAppearance();
}

export async function loadRuntimeSettings() {
  try {
    const settings = await invoke('get_runtime_settings');
    applySettings(settings);
    persistSettings();
    syncA11yFromSettings(state.settings);
  } catch (error) {
    console.warn('Unable to load runtime settings from backend:', error);
  }
}

export async function syncRuntimeSettingsToBackend({ silent = false, refreshStatus = true } = {}) {
  const synced = await invoke('update_runtime_settings', { settings: runtimeSettingsPayload() });
  applySettings(synced);
  persistSettings();
  if (refreshStatus) {
    await loadSystemInfo();
  }
  if (!silent) {
    showToast(t('settings.settingsSaved'), 'success');
  }
  return synced;
}

export async function openPath(path) {
  const normalizedPath = String(path || '').replace(/[\r\n]+/g, '').trim();
  if (!normalizedPath || ['Loading...', 'Source directory', 'Unavailable', t('common.loading'), t('common.sourceDirectory'), t('common.unavailable')].includes(normalizedPath)) return;

  try {
    await revealPath(normalizedPath);
  } catch (_) {
    showToast(t('settings.couldNotOpenFolder'), 'error');
  }
}

export async function loadSystemInfo() {
  try {
    const [info, runtimeStatus] = await Promise.all([
      invoke('get_system_info'),
      invoke('get_runtime_status')
    ]);
    lastSystemInfo = info || {};
    lastRuntimeStatus = runtimeStatus || {};
  } catch (error) {
    console.error('Failed to load system info:', error);
  }
}
