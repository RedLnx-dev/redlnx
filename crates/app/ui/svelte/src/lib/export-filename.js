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
//   {n}      1-based counter, zero-padded to 3; {n:5} pads to 5, {n:1} not at
//            all, {n:4:120} pads to 4 and starts from 120
//   {date}   capture date as YYYY-MM-DD; {date:YYMMDD} in that pattern
//   {time}   capture time as HHmmss; {time:HH-mm} in that pattern
//   {number} the number the camera gave the file
//   {folder} name of the folder the photo is in
//   {camera} camera model; {title} the photo's IPTC title
//   {preset} export preset name; empty when no preset is active
//   {variant} the copy's name; empty for the photo itself. Appended when the
//            template omits it: a copy shares the photo's file name.
// A token without a value is empty; one the context does not know, or with
// options it cannot read, stays verbatim so a typo shows in the live preview.

import { basename, parentDir } from '../../shared/path.js';

export const DEFAULT_EXPORT_TEMPLATE = '{name}';
export const EXPORT_NAME_TOKENS = Object.freeze([
  'name', 'date', 'n', 'preset', 'variant',
]);
export const PHOTO_NAME_TOKENS = Object.freeze([
  'name', 'date', 'time', 'n', 'number', 'camera', 'folder', 'title',
]);
export const DATE_PATTERNS = Object.freeze([
  'YYYY-MM-DD', 'YYYYMMDD', 'YYMMDD', 'YYYY_MM_DD', 'DD-MM-YYYY', 'MM-DD-YYYY', 'YYYY-MM', 'YYYY',
]);
export const TIME_PATTERNS = Object.freeze(['HHmmss', 'HH-mm-ss', 'HHmm', 'HH-mm']);
const TOKEN = /\{(name|date|time|preset|variant|camera|number|folder|title|n)(?::([^{}]*))?\}/g;
// In saved export templates other brace expressions are literal file name text.
const EXPORT_TOKEN = /\{(name|date|preset|variant|n)(?::(\d+))?\}/g;

// Reserved on Windows whatever the extension: a file so named cannot be created.
export const RESERVED = new Set([
  'con', 'prn', 'aux', 'nul',
  'com1', 'com2', 'com3', 'com4', 'com5', 'com6', 'com7', 'com8', 'com9',
  'lpt1', 'lpt2', 'lpt3', 'lpt4', 'lpt5', 'lpt6', 'lpt7', 'lpt8', 'lpt9',
]);

// Reserved punctuation and control characters; spaces stay.
// eslint-disable-next-line no-control-regex
export const ILLEGAL = /[<>:"|?*\u0000-\u001f]|[/\\]/g;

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

/// The clock of the camera as the catalog stores it (capture-wall-clock.js),
/// in a pattern of YYYY YY MM DD HH mm ss; empty when absent or invalid.
export function captureClock(value, pattern) {
  const found = /^(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2}))?)?/.exec(String(value ?? ''));
  if (!found) return '';
  const [, YYYY, MM, DD, HH = '00', mm = '00', ss = '00'] = found;
  const parts = { YYYY, YY: YYYY.slice(2), MM, DD, HH, mm, ss };
  return pattern.replace(/YYYY|YY|MM|DD|HH|mm|ss/g, (part) => parts[part]);
}

// The number of the shot: the last run of digits long enough to be one, or the
// last there is.
function shotNumber(stem) {
  const runs = stem.match(/\d+/g) ?? [];
  return runs.filter((run) => run.length >= 3).at(-1) ?? runs.at(-1) ?? '';
}

const COUNTER = /^(\d+)(?::(\d+))?$/;
const CLOCK_PATTERN = /^(?:YYYY|YY|MM|DD|HH|mm|ss|[-_. ])+$/;

function readsOption(token, option) {
  if (option === undefined) return true;
  if (token === 'n') return COUNTER.test(option);
  return (token === 'date' || token === 'time') && CLOCK_PATTERN.test(option);
}

// The value of a token; null leaves it as it is written.
function tokenValue(token, option, context) {
  if (!readsOption(token, option)) return null;
  if (token === 'n') {
    const [, width, start] = COUNTER.exec(option ?? '3');
    const index = Number.isFinite(Number(context.index)) ? Number(context.index) : 0;
    return String(index + Number(start ?? 1)).padStart(Math.min(9, Number(width)), '0');
  }
  if (token === 'date' || token === 'time') {
    if (token === 'date' && option === undefined && context.date !== undefined) return context.date;
    const pattern = option ?? (token === 'date' ? DATE_PATTERNS[0] : TIME_PATTERNS[0]);
    return captureClock(context.captureTs, pattern);
  }
  if (token === 'name') return stemOf(context.path);
  if (token === 'number') return shotNumber(stemOf(context.path));
  if (token === 'folder') return parentDir(context.path) ? basename(parentDir(context.path)) : '';
  return context[token] === undefined ? null : String(context[token] ?? '');
}

/// `source` with its tokens replaced for one photo. `missing` collects the
/// tokens the photo has no value for.
export function expandTokens(source, context, missing = null, grammar = TOKEN) {
  return String(source ?? '').replace(grammar, (whole, token, option) => {
    const value = tokenValue(token, option, context);
    if (value === null) return whole;
    if (!value) missing?.add(token);
    return value;
  });
}

/// The template as its tokens and the free text between them, in order:
/// `{ text }` or `{ text, token, option }`, whose texts join to the template.
export function templateParts(template, exporting = false) {
  const source = String(template ?? '');
  const parts = [];
  let end = 0;
  for (const match of source.matchAll(exporting ? EXPORT_TOKEN : TOKEN)) {
    if (!readsOption(match[1], match[2])) continue;
    if (match.index > end) parts.push({ text: source.slice(end, match.index) });
    parts.push({ text: match[0], token: match[1], option: match[2] });
    end = match.index + match[0].length;
  }
  if (end < source.length) parts.push({ text: source.slice(end) });
  return parts;
}

/// One name stem (no extension) from `template` and one photo's context.
/// `context`: { path, index (0-based), captureTs, preset, variantKind, variantLabel }.
export function buildExportName(template, context = {}) {
  const source = String(template ?? '').trim() || DEFAULT_EXPORT_TEMPLATE;
  const variant =
    context.variantKind && context.variantKind !== 'master'
      ? String(context.variantLabel ?? '')
      : '';
  // Both spellings: callers hand this a photo row straight from the backend
  // (`capture_ts`) as often as a hand-built context.
  const captureTs = context.captureTs ?? context.capture_ts;
  const substituted = expandTokens(source, {
    path: context.path,
    index: context.index,
    captureTs,
    date: captureDateOf(captureTs),
    preset: String(context.preset ?? ''),
    variant,
  }, null, EXPORT_TOKEN);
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
