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

// Named complete export option sets, validated by `normalizeExportOptions` like
// `export-options.js`. Stock presets are read-only: saving under a stock name
// stores a personal preset beside it.

import { normalizeExportOptions } from './export-options.js';

const STORAGE_KEY = 'redlnx.export.presets.v1';

export const BUILTIN_EXPORT_PRESETS = Object.freeze([
  {
    id: 'builtin:web-2048',
    name: 'JPEG web, 2048 px, sRGB',
    builtin: true,
    options: {
      format: 'jpg',
      quality: 85,
      maxDimension: 2048,
      resolutionDpi: 300,
      outputProfile: 'srgb',
      embedMetadata: false,
      nameTemplate: '{name}',
    },
  },
  {
    id: 'builtin:jpeg-full',
    name: 'JPEG full quality, original size',
    builtin: true,
    options: {
      format: 'jpg',
      quality: 100,
      maxDimension: 0,
      resolutionDpi: 300,
      outputProfile: 'srgb',
      embedMetadata: true,
      nameTemplate: '{name}',
    },
  },
  {
    id: 'builtin:tiff-print',
    name: 'TIFF 16-bit, print',
    builtin: true,
    options: {
      format: 'tiff',
      quality: 100,
      maxDimension: 0,
      resolutionDpi: 300,
      outputProfile: 'adobe-rgb',
      embedMetadata: true,
      nameTemplate: '{name}',
    },
  },
]);

function readRaw() {
  try {
    const parsed = JSON.parse(localStorage.getItem(STORAGE_KEY) || '[]');
    return Array.isArray(parsed) ? parsed : [];
  } catch (_) {
    return [];
  }
}

function writeRaw(presets) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(presets));
  } catch (_) {}
}

/// Personal presets only, each validated on the way out.
export function loadExportPresets() {
  return readRaw()
    .filter((entry) => entry && typeof entry.name === 'string' && entry.name.trim())
    .map((entry) => ({
      id: String(entry.id || `user:${entry.name}`),
      name: entry.name.trim(),
      builtin: false,
      options: normalizeExportOptions(entry.options),
    }));
}

/// Stock first, then personal — the order the picker shows.
export function allExportPresets() {
  return [...BUILTIN_EXPORT_PRESETS, ...loadExportPresets()];
}

export function findExportPreset(id) {
  return allExportPresets().find((preset) => preset.id === id) ?? null;
}

/// Save `options` under `name`, replacing a personal preset of that name (a
/// stock one stays). Returns the stored preset, or null for an empty name.
export function saveExportPreset(name, options) {
  const clean = String(name ?? '').trim();
  if (!clean) return null;
  const preset = {
    id: `user:${clean.toLowerCase()}`,
    name: clean,
    builtin: false,
    options: normalizeExportOptions(options),
  };
  const kept = loadExportPresets().filter((entry) => entry.id !== preset.id);
  writeRaw([...kept, preset]);
  return preset;
}

/// Delete a personal preset. Stock presets are not deletable; the call is a
/// no-op rather than an error so the caller needs no special case.
export function deleteExportPreset(id) {
  const remaining = loadExportPresets().filter((preset) => preset.id !== id);
  writeRaw(remaining);
  return remaining;
}
