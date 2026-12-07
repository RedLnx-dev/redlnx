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

//! Settings feature: pure helpers (no DOM, no app `state`, no module-level
//! mutable state).

import { DEFAULT_SETTINGS, SUPPORTED_THEMES, LEGACY_THEME_MAP, ENGINE_DEFINITIONS } from './constants.js';

export function normalizeTheme(theme) {
  const value = String(theme || '').trim().toLowerCase();
  if (!value) {
    return DEFAULT_SETTINGS.theme;
  }
  if (LEGACY_THEME_MAP[value]) {
    return LEGACY_THEME_MAP[value];
  }
  const { id, scheme } = themeParts(value);
  return SUPPORTED_THEMES.has(id) ? joinTheme(id, scheme) : DEFAULT_SETTINGS.theme;
}

export function themeParts(theme) {
  const value = String(theme || '');
  return value.endsWith('-light')
    ? { id: value.slice(0, -'-light'.length), scheme: 'light' }
    : { id: value, scheme: 'dark' };
}

export function joinTheme(id, scheme) {
  return scheme === 'light' ? `${id}-light` : id;
}

export function normalizeDevice(device) {
  const value = String(device || '').trim().toLowerCase();
  return ['auto', 'custom', 'cuda', 'rocm', 'migraphx', 'ncnn-vulkan', 'vulkan', 'directml', 'metal', 'cpu'].includes(value) ? value : DEFAULT_SETTINGS.device;
}

export function isWindowsSystem(systemInfo = {}) {
  return String(systemInfo.os || '').trim().toLowerCase() === 'windows';
}

export function isMacSystem(systemInfo = {}) {
  return String(systemInfo.os || '').trim().toLowerCase() === 'macos';
}

export function isLinuxSystem(systemInfo = {}) {
  return String(systemInfo.os || '').trim().toLowerCase() === 'linux';
}

export function linuxVulkanPackageHint() {
  return 'System deps: Fedora dnf install vulkan-loader mesa-vulkan-drivers vulkan-tools; Debian/Ubuntu apt install libvulkan1 mesa-vulkan-drivers vulkan-tools; Arch pacman -S vulkan-icd-loader vulkan-radeon vulkan-tools (or vulkan-intel/nvidia-utils for your GPU).';
}

// What Settings calls an engine. The id names the runtime package; on macOS the
// `vulkan` package runs WebGPU on Metal.
export function engineDisplayName(engine, systemInfo = {}) {
  if (engine === 'vulkan' && isMacSystem(systemInfo)) return 'WebGPU (Metal)';
  return ENGINE_DEFINITIONS[engine]?.provider || engine;
}
