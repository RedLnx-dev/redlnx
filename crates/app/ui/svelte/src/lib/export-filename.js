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

// Export filename builder. A bug here is silent on disk (wrong name, or one
// file overwriting another).
//
// Template tokens:
//   {name}   original file stem
//   {n}      1-based counter, zero-padded to 3; {n:5} pads to 5, {n:1} not at all
//   {date}   capture date as YYYY-MM-DD; empty when the photo has none
//   {preset} export preset name; empty when no preset is active
//   {variant} the copy's name; empty for the photo itself. Appended when the
//            template omits it: a copy shares the photo's file name.
// An unknown token stays verbatim so a typo shows in the live preview.

import { basename } from '../../shared/path.js';

export const DEFAULT_EXPORT_TEMPLATE = '{name}';
export const EXPORT_NAME_TOKENS = Object.freeze([
  '{name}',
  '{n}',
  '{date}',
  '{preset}',
  '{variant}',
]);

// Reserved on Windows whatever the extension: a file so named cannot be created.
const RESERVED = new Set([
  'con', 'prn', 'aux', 'nul',
  'com1', 'com2', 'com3', 'com4', 'com5', 'com6', 'com7', 'com8', 'com9',
  'lpt1', 'lpt2', 'lpt3', 'lpt4', 'lpt5', 'lpt6', 'lpt7', 'lpt8', 'lpt9',
]);

// Reserved punctuation and control characters; spaces stay.
// eslint-disable-next-line no-control-regex
const ILLEGAL = /[<>:"|?*\u0000-\u001f]|[/\\]/g;

const MAX_STEM = 120;
const MAX_COLLISION_SUFFIX = 64;

/// Mirror of Rust `sanitize_collision_suffix`: keeps leading `-`/`_`/space so
/// suffixes like `-copy` or `_v2` preview verbatim while staying valid across
/// Windows, macOS and Linux.
export function sanitizeCollisionSuffix(value) {
  const cleaned = String(value ?? '')
    .replace(ILLEGAL, '')
    .slice(0, MAX_COLLISION_SUFFIX)
    .replace(/[ .]+$/, '');
  return cleaned.replace(/[. ]+/g, '') ? cleaned : '';
}

export function previewCollisionName(filename, suffix) {
  if (!filename) return '';
  const clean = sanitizeCollisionSuffix(suffix) || '-1';
  const dot = filename.lastIndexOf('.');
  return dot > 0 ? `${filename.slice(0, dot)}${clean}${filename.slice(dot)}` : `${filename}${clean}`;
}

/// Strip everything a filesystem refuses, then tidy what the substitution left
/// behind. Never returns an empty string.
export function sanitizeFilename(value) {
  let out = String(value ?? '')
    .replace(ILLEGAL, '-')
    .replace(/[-_ ]{2,}/g, (run) => run[0])
    .replace(/^[-_ .]+|[-_ .]+$/g, '');
  if (out.length > MAX_STEM) out = out.slice(0, MAX_STEM).replace(/[-_ .]+$/, '');
  if (!out) return 'export';
  if (RESERVED.has(out.toLowerCase())) return `_${out}`;
  return out;
}

/// The on-disk extension for an export format token (`png16` writes a `.png`).
export function extensionForFormat(format) {
  const value = String(format ?? '');
  if (value === 'jpg') return 'jpg';
  if (value.startsWith('webp')) return 'webp';
  if (value.startsWith('png')) return 'png';
  if (value.startsWith('tiff')) return 'tiff';
  return value;
}

export function stemOf(path) {
  const base = basename(path);
  return base.replace(/\.[^.]+$/, '');
}

/// `YYYY-MM-DD` from anything `Date` accepts; empty string when absent or invalid.
export function captureDateOf(value) {
  if (!value) return '';
  const parsed = new Date(value);
  if (Number.isNaN(parsed.getTime())) return '';
  const month = String(parsed.getMonth() + 1).padStart(2, '0');
  const day = String(parsed.getDate()).padStart(2, '0');
  return `${parsed.getFullYear()}-${month}-${day}`;
}

/// One name stem (no extension) from `template` and one photo's context.
/// `context`: { path, index (0-based), captureTs, preset, variantKind, variantLabel }.
export function buildExportName(template, context = {}) {
  const source = String(template ?? '').trim() || DEFAULT_EXPORT_TEMPLATE;
  const variant =
    context.variantKind && context.variantKind !== 'master'
      ? String(context.variantLabel ?? '')
      : '';
  const values = {
    variant,
    name: stemOf(context.path),
    // Both spellings: callers hand this a photo row straight from the backend
    // (`capture_ts`) as often as a hand-built context.
    date: captureDateOf(context.captureTs ?? context.capture_ts),
    preset: String(context.preset ?? ''),
  };
  const counter = Number.isFinite(Number(context.index)) ? Number(context.index) + 1 : 1;
  const substituted = source.replace(
    /\{(name|date|preset|variant|n)(?::(\d+))?\}/g,
    (whole, token, width) => {
      if (token !== 'n') return width === undefined ? values[token] : whole;
      const pad = width === undefined ? 3 : Math.min(9, Number(width));
      return String(counter).padStart(pad, '0');
    },
  );
  const named = variant && !source.includes('{variant}') ? `${substituted} ${variant}` : substituted;
  return sanitizeFilename(named);
}

/// Filenames for a batch, collision-free within it: repeats get `-2`, `-3`…
/// Case-insensitive, as the target filesystem may be.
export function buildExportNames(template, items, { extension, preset } = {}) {
  const ext = String(extension ?? '').replace(/^\./, '');
  const seen = new Map();
  return (items ?? []).map((item, index) => {
    const photo = typeof item === 'string' ? { path: item } : (item ?? {});
    const stem = buildExportName(template, {
      path: photo.path,
      index,
      captureTs: photo.capture_ts,
      variantKind: photo.variant_kind,
      variantLabel: photo.variant_label,
      preset,
    });
    const key = stem.toLowerCase();
    const taken = seen.get(key) ?? 0;
    seen.set(key, taken + 1);
    const unique = taken === 0 ? stem : `${stem}-${taken + 1}`;
    return ext ? `${unique}.${ext}` : unique;
  });
}
