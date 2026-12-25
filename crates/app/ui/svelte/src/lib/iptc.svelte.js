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

// The IPTC fields of the photos, as their sidecars or the catalog hold them,
// the templates that fill them, and the texts that differ from photo to photo.
// Field keys are the backend's (xmp_writer/iptc.rs).

import { invoke } from '../../core/tauri.js';
import { expandTokens } from './export-filename.js';

// In each group the fields used most come first.
export const IPTC_GROUPS = Object.freeze([
  ['content', ['title', 'caption', 'headline', 'persons', 'event', 'altText', 'captionWriter']],
  ['creator', [
    'creator', 'creatorTitle', 'contactEmail', 'contactPhone', 'contactUrl', 'contactAddress',
    'contactPostcode', 'contactCity', 'contactRegion', 'contactCountry',
  ]],
  ['rights', ['copyright', 'credit', 'copyrightStatus', 'usageTerms', 'copyrightUrl', 'source']],
  ['location', ['city', 'country', 'countryCode', 'state', 'sublocation']],
  ['delivery', ['jobId', 'instructions']],
]);
export const IPTC_FIELDS = Object.freeze(IPTC_GROUPS.flatMap(([, fields]) => fields));
export const COPYRIGHT_STATUSES = Object.freeze([
  ['', 'statusUnknown'], ['True', 'statusCopyrighted'], ['False', 'statusPublic'],
]);

export const loadIptc = (paths) => invoke('library_iptc', { paths });

const READ_AT_ONCE = 32;

/// Reads the fields of `paths` a few photos at a time: `onread` gets
/// `{ path, fields }`, or `{ path, error }` for a sidecar that cannot be read.
export async function loadIptcFields(paths, { onread, isCurrent = () => true }) {
  for (let at = 0; at < paths.length && isCurrent(); at += READ_AT_ONCE) {
    const part = paths.slice(at, at + READ_AT_ONCE);
    const read = await loadIptc(part).then(
      (rows) => part.map((path, index) => ({ path, fields: rows[index] ?? {} })),
      // One sidecar out of order refuses the whole request: asked one by one,
      // the others answer.
      () => Promise.all(part.map((path) => loadIptc([path]).then(
        ([fields]) => ({ path, fields: fields ?? {} }),
        (error) => ({ path, error: reasonOf(String(error), path) }),
      ))),
    );
    if (isCurrent()) onread(read);
  }
}

const reasonOf = (line, path) => (line.startsWith(`${path}: `) ? line.slice(path.length + 2) : line);

/// Writes `change` to the photos, an empty value to take a field out, and
/// tells the panels that show them.
export async function updateIptc(paths, change) {
  const report = await invoke('library_iptc_update', { paths, change });
  window.dispatchEvent(new CustomEvent('redlnx:iptc-updated', { detail: { paths } }));
  return report;
}

const WRITE_AT_ONCE = 50;

/// Writes one change per photo, `[{ path, change }]`: the photos that take the
/// same one go together. Resolves to the reason of each photo not written.
export async function writeIptcChanges(changes, onprogress = () => {}) {
  const groups = new Map();
  for (const { path, change } of changes) {
    const key = JSON.stringify(Object.entries(change).sort(([left], [right]) => (left < right ? -1 : 1)));
    if (!groups.has(key)) groups.set(key, { change, paths: [] });
    groups.get(key).paths.push(path);
  }
  const failed = new Map();
  let done = 0;
  for (const { change, paths } of groups.values()) {
    for (let at = 0; at < paths.length; at += WRITE_AT_ONCE) {
      const part = paths.slice(at, at + WRITE_AT_ONCE);
      try {
        for (const line of (await updateIptc(part, change)).failed) {
          const path = part.find((candidate) => line.startsWith(`${candidate}: `)) ?? part[0];
          failed.set(path, reasonOf(line, path));
        }
      } catch (error) {
        for (const path of part) failed.set(path, String(error));
      }
      done += part.length;
      onprogress(done);
    }
  }
  return failed;
}

// ── Texts that differ from photo to photo ─────────────────────────────────

/// The variables a text field can hold: those of a file name, and the photo's
/// own fields.
const OWN_FIELDS = ['city', 'state', 'country', 'event', 'persons', 'creator', 'headline'];
export const TEXT_VARIABLES = Object.freeze(['date', 'time', 'n', 'name', 'number', 'folder', 'camera', 'title', ...OWN_FIELDS]);
const VARIABLE = new RegExp(`\\{(?:${TEXT_VARIABLES.join('|')})(?::[^{}]*)?\\}`);
const OWN_FIELD = new RegExp(`\\{(${OWN_FIELDS.join('|')})\\}`, 'g');

export const hasVariables = (text) => VARIABLE.test(String(text ?? ''));

/// `text` for one photo: `{ path, index, captureTs, camera, fields }`.
export function expandText(text, { fields = {}, ...photo }, missing = null) {
  const named = String(text ?? '').replace(OWN_FIELD, (_, key) => {
    if (!fields[key]) missing?.add(key);
    return fields[key] ?? '';
  });
  return expandTokens(named, { ...photo, title: fields.title ?? '', camera: photo.camera ?? '' }, missing);
}

/// The change `fields` makes to one photo, its variables replaced.
export const expandFields = (fields, photo) =>
  Object.fromEntries(Object.entries(fields).map(([key, value]) => [
    key, hasVariables(value) ? expandText(value, { ...photo, fields: { ...photo.fields, ...fields } }) : value,
  ]));

const DETAILS_AT_ONCE = 8;

/// Writes the fields of a template to photos just imported, known by path only.
/// A field a photo already holds stays as it is, and a text whose variables
/// all come out empty is no value.
export async function writeIptcTemplate(paths, fields) {
  const held = new Map();
  const failed = new Map();
  await loadIptcFields(paths, {
    onread: (read) => {
      for (const { path, fields: own, error } of read) own ? held.set(path, own) : failed.set(path, error);
    },
  });
  const named = Object.values(fields).some(hasVariables);
  const changes = [];
  for (let at = 0; at < paths.length; at += DETAILS_AT_ONCE) {
    const part = paths.slice(at, at + DETAILS_AT_ONCE);
    const details = await Promise.all(
      part.map((path) => named && invoke('library_asset_details_for_path', { path }).catch(() => null)),
    );
    part.forEach((path, index) => {
      const own = held.get(path);
      if (!own) return;
      const free = Object.fromEntries(Object.entries(fields).filter(([key]) => !own[key]));
      const { capture_ts: captureTs, model: camera } = details[index] || {};
      const change = Object.fromEntries(
        Object.entries(expandFields(free, { path, index: at + index, captureTs, camera, fields: own }))
          .filter(([, value]) => String(value).trim()),
      );
      if (Object.keys(change).length) changes.push({ path, change });
    });
  }
  return new Map([...failed, ...(await writeIptcChanges(changes))]);
}

// ── The window ────────────────────────────────────────────────────────────

// The photos in the editor; null while it is closed.
export const iptcEditor = $state({ photos: null });

export function openIptcEditor(assets) {
  // A sidecar belongs to the file: a photo and its copies are one.
  const photos = [...new Map(assets.filter((asset) => asset?.path).map((asset) => [asset.path, asset])).values()];
  if (photos.length) iptcEditor.photos = photos;
}

// The fields copied from a photo, for as long as the app runs.
export const iptcClipboard = $state({ fields: null, name: '' });

// ── Templates and values used before, kept on this computer ───────────────

function stored(key, fallback) {
  try {
    return JSON.parse(localStorage.getItem(key)) ?? fallback;
  } catch {
    return fallback;
  }
}

function store(key, value) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    return;
  }
}

const TEMPLATES_KEY = 'redlnx.iptc.templates';

function readTemplates() {
  const list = stored(TEMPLATES_KEY, []);
  return Array.isArray(list) ? list.filter((entry) => entry?.name && entry?.fields) : [];
}

export const iptcTemplates = $state({ list: readTemplates() });

function storeTemplates(list) {
  iptcTemplates.list = list;
  store(TEMPLATES_KEY, list);
}

/// Keeps `fields` under `name`, in place of a template of that name.
export function saveIptcTemplate(name, fields) {
  const kept = iptcTemplates.list.filter((entry) => entry.name !== name);
  storeTemplates([...kept, { name, fields }].sort((left, right) => left.name.localeCompare(right.name)));
}

export const deleteIptcTemplate = (name) => storeTemplates(iptcTemplates.list.filter((entry) => entry.name !== name));
export const iptcTemplate = (name) => iptcTemplates.list.find((entry) => entry.name === name) ?? null;

const USED_KEY = 'redlnx.iptc.used';
const USED_MAX = 12;
// What tells one photo from the next is not worth suggesting for another.
const NOT_SUGGESTED = new Set(['title', 'caption', 'headline', 'altText', 'copyrightStatus']);
export const isSuggested = (key) => !NOT_SUGGESTED.has(key);

const usedValues = $state({ byField: stored(USED_KEY, {}) });

export function rememberIptcValues(fields) {
  const byField = { ...usedValues.byField };
  for (const [key, value] of Object.entries(fields)) {
    if (!value || !isSuggested(key)) continue;
    byField[key] = [value, ...(byField[key] ?? []).filter((used) => used !== value)].slice(0, USED_MAX);
  }
  usedValues.byField = byField;
  store(USED_KEY, byField);
}

/// The values to offer for a field: the last ones used, then those of the
/// photos at hand.
export function iptcSuggestions(key, atHand = []) {
  if (!isSuggested(key)) return [];
  const notice = key === 'copyright' ? ['© {date:YYYY} {creator}'] : [];
  return [...new Set([...(usedValues.byField[key] ?? []), ...atHand, ...notice].filter(Boolean))];
}
