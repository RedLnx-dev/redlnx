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

const STORAGE_KEY = 'redlnx.export.options.v1';
const WATERMARK_KEY = 'redlnx.export.watermark.v1';

const FORMATS = new Set(['jpg', 'webp', 'webp-lossless', 'avif', 'jxl', 'png', 'png16', 'tiff', 'tiff32f']);
const LOSSY_FORMATS = new Set(['jpg', 'webp', 'avif', 'jxl']);
const PROFILES = new Set(['srgb', 'display-p3', 'adobe-rgb', 'rec2020', 'prophoto']);
const RESOLUTION_FORMATS = new Set(['jpg', 'png', 'png16', 'tiff', 'tiff32f']);
const EXISTING_FILES_POLICIES = new Set(['unique', 'suffix', 'overwrite', 'skip']);

export const DEFAULT_EXPORT_RESOLUTION_DPI = 300;
export const DEFAULT_EXPORT_MAX_SIZE_KB = 500;
export const MAX_EXPORT_MAX_SIZE_KB = 1_000_000;
export const DEFAULT_COLLISION_SUFFIX = '-copy';

export const DEFAULT_EXPORT_OPTIONS = Object.freeze({
  format: 'jpg',
  quality: 92,
  maxFileSizeKb: 0,
  maxDimension: 0,
  resolutionDpi: DEFAULT_EXPORT_RESOLUTION_DPI,
  outputProfile: 'srgb',
  embedMetadata: true,
  nameTemplate: '{name}',
  existingFiles: 'unique',
  collisionSuffix: DEFAULT_COLLISION_SUFFIX,
  plugins: [],
});

/// The validator for every option set read back from localStorage (last-used
/// set and saved presets), so a stale or hand-edited entry cannot put an
/// unsupported format or quality into an export payload.
///
/// A preset carries no watermark: the mark is a job-level choice from the
/// library (`loadWatermarkSelection`), so a stored `watermark` field is dropped
/// (the migration made it a library entry).
export function normalizeExportOptions(raw) {
  const saved = raw ?? {};
  const resolutionDpi = Number(saved.resolutionDpi);
  const maxFileSizeKb = Math.round(Number(saved.maxFileSizeKb) || 0);
  return {
    format: FORMATS.has(saved.format) ? saved.format : DEFAULT_EXPORT_OPTIONS.format,
    quality: Math.min(100, Math.max(40, Number(saved.quality) || DEFAULT_EXPORT_OPTIONS.quality)),
    maxFileSizeKb:
      Number.isFinite(maxFileSizeKb) && maxFileSizeKb > 0
        ? Math.min(MAX_EXPORT_MAX_SIZE_KB, maxFileSizeKb)
        : 0,
    maxDimension: Math.max(0, Number(saved.maxDimension) || 0),
    resolutionDpi:
      Number.isInteger(resolutionDpi) && resolutionDpi >= 1 && resolutionDpi <= 65535
        ? resolutionDpi
        : DEFAULT_EXPORT_RESOLUTION_DPI,
    outputProfile: PROFILES.has(saved.outputProfile)
      ? saved.outputProfile
      : DEFAULT_EXPORT_OPTIONS.outputProfile,
    embedMetadata: saved.embedMetadata !== false,
    plugins: Array.isArray(saved.plugins) ? saved.plugins.filter((plugin) => typeof plugin?.plugin_id === 'string' && ['smart', 'upscale'].includes(plugin.slot)).map((plugin) => ({ plugin_id: plugin.plugin_id, slot: plugin.slot, parameters: plugin.parameters && typeof plugin.parameters === 'object' && !Array.isArray(plugin.parameters) ? plugin.parameters : {} })) : [],
    nameTemplate:
      typeof saved.nameTemplate === 'string' && saved.nameTemplate.trim()
        ? saved.nameTemplate
        : DEFAULT_EXPORT_OPTIONS.nameTemplate,
    existingFiles: EXISTING_FILES_POLICIES.has(saved.existingFiles)
      ? saved.existingFiles
      : DEFAULT_EXPORT_OPTIONS.existingFiles,
    collisionSuffix:
      typeof saved.collisionSuffix === 'string'
        ? saved.collisionSuffix.slice(0, 64)
        : DEFAULT_EXPORT_OPTIONS.collisionSuffix,
  };
}

export function formatWritesPhysicalResolution(format) {
  return RESOLUTION_FORMATS.has(format);
}

/// Mirrors `OutputFormat::supports_quality`: lossy formats that can fit a
/// target file size by searching quality.
export function formatSupportsQuality(format) {
  return LOSSY_FORMATS.has(format);
}

export function effectiveMaxFileSizeKb(format, maxFileSizeKb) {
  const value = Math.round(Number(maxFileSizeKb) || 0);
  return formatSupportsQuality(format) && Number.isFinite(value) && value > 0
    ? Math.min(MAX_EXPORT_MAX_SIZE_KB, value)
    : null;
}

export function formatHasSelectableOutputProfile(format) {
  return format !== 'tiff32f';
}

/// Mirrors `OutputFormat::takes_watermark`: the backend never brands a
/// scene-linear TIFF with the job's mark, so the UI shows it unmarked.
export function formatTakesWatermark(format) {
  return format !== 'tiff32f';
}

/// Mirrors the plugin export gate (`app-support/src/plugins/export.rs`): enhancer
/// plugins need a display-referred image, which a scene-linear TIFF is not.
export function formatTakesPlugins(format) {
  return format !== 'tiff32f';
}

export function outputProfileForFormat(format, selectedProfile) {
  if (format === 'tiff32f') return 'rec2020';
  if (!formatHasSelectableOutputProfile(format)) return 'srgb';
  return PROFILES.has(selectedProfile) ? selectedProfile : DEFAULT_EXPORT_OPTIONS.outputProfile;
}

export function loadExportOptions() {
  try {
    return normalizeExportOptions(JSON.parse(localStorage.getItem(STORAGE_KEY) || '{}'));
  } catch (_) {
    return { ...DEFAULT_EXPORT_OPTIONS };
  }
}

export function saveExportOptions(options) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(options));
  } catch (_) {}
}

/// Empty is the ONLY road to an unbranded export, and it is the user's choice.
export function loadWatermarkSelection() {
  try {
    return String(localStorage.getItem(WATERMARK_KEY) || '');
  } catch (_) {
    return '';
  }
}

export function saveWatermarkSelection(name) {
  try {
    localStorage.setItem(WATERMARK_KEY, String(name || ''));
  } catch (_) {}
}
