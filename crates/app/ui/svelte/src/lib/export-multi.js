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

import { buildExportNames, extensionForFormat, sanitizeFilename } from './export-filename.js';
import {
  effectiveMaxFileSizeKb,
  formatTakesPlugins,
  formatTakesWatermark,
  normalizeExportOptions,
  outputProfileForFormat,
} from './export-options.js';

const SELECTION_KEY = 'redlnx.export.multi.v1';

/// `unmarkedIds` are the targets that opted OUT of the job's watermark — the
/// web-branded / print-clean case in one run. Absent = every target takes it.
/// `current` is whether the dialog's own settings are an output beside the
/// ticked recipes.
export function loadMultiSelection() {
  try {
    const saved = JSON.parse(localStorage.getItem(SELECTION_KEY) || '{}');
    return {
      presetIds: Array.isArray(saved.presetIds) ? saved.presetIds.map(String) : [],
      current: saved.current !== false,
      separateFolders: saved.separateFolders !== false,
      unmarkedIds: Array.isArray(saved.unmarkedIds) ? saved.unmarkedIds.map(String) : [],
    };
  } catch (_) {
    return { presetIds: [], current: true, separateFolders: true, unmarkedIds: [] };
  }
}

export function saveMultiSelection(selection) {
  try {
    localStorage.setItem(SELECTION_KEY, JSON.stringify(selection));
  } catch (_) {}
}

export function toggleId(ids, id) {
  return ids.includes(id) ? ids.filter((entry) => entry !== id) : [...ids, id];
}

export function selectedExportPresets({ presets, checkedIds, activeId, currentOptions, drafts = {} }) {
  return presets.filter((preset) => checkedIds.includes(preset.id)).map((preset) => ({
    ...preset,
    options: preset.id === activeId ? currentOptions : drafts[preset.id] || preset.options,
  }));
}

export function buildMultiTargets({
  presets,
  rows,
  nameTemplate,
  separateFolders,
  unmarkedIds = [],
}) {
  const many = presets.length > 1;
  return presets.map((preset) => {
    const options = normalizeExportOptions(preset.options);
    const extension = extensionForFormat(options.format);
    return {
      id: preset.id,
      name: preset.name,
      format: options.format,
      quality: options.quality,
      maxFileSizeKb: effectiveMaxFileSizeKb(options.format, options.maxFileSizeKb),
      maxDimension: options.maxDimension > 0 ? options.maxDimension : null,
      resolutionDpi: options.resolutionDpi,
      outputProfile: outputProfileForFormat(options.format, options.outputProfile),
      embedMetadata: options.embedMetadata !== false,
      subfolder: many && separateFolders ? sanitizeFilename(preset.name) : null,
      outputNames: buildExportNames(nameTemplate ?? options.nameTemplate, rows, {
        extension,
        preset: preset.name,
      }),
      applyWatermark: formatTakesWatermark(options.format) && !unmarkedIds.includes(preset.id),
      plugins: formatTakesPlugins(options.format) ? options.plugins : [],
    };
  });
}
