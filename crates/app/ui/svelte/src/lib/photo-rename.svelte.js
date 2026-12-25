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

// Renames photos on disk from a name template. Every clash, forbidden character
// and overlong name is settled here, before a file is touched; the backend
// checks again as it writes.

import { basename, extension, normalizePathKey, parentDir } from '../../shared/path.js';
import { flushDevelopAutosave } from '../../features/manual-edit/autosave.js';
import { manualEdit } from './store-bridge.js';
import { ILLEGAL, RESERVED, expandTokens, stemOf } from './export-filename.js';
import { invoke, libraryFileopsUndo, libraryRenamePhotos, showToast, t } from './library-bridge.js';

export const loadRenameScope = (assetIds) => invoke('library_rename_scope', { assetIds });

// The photos in the window; null while it is closed.
export const photoRename = $state({ assets: null });

export function openPhotoRename(assets) {
  const photos = [...new Map(assets.filter((asset) => asset?.asset_id && asset.path)
    .map((asset) => [String(asset.asset_id), asset])).values()];
  if (photos.length) photoRename.assets = photos;
}

const TEMPLATES_KEY = 'redlnx.rename.templates';
const LAST_KEY = 'redlnx.rename.last';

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

const savedList = stored(TEMPLATES_KEY, []);
export const nameTemplates = $state({
  list: Array.isArray(savedList) ? savedList.filter((entry) => entry?.name && entry?.template) : [],
});

export function saveNameTemplate(name, template) {
  nameTemplates.list = [...nameTemplates.list.filter((entry) => entry.name !== name), { name, template }]
    .sort((left, right) => left.name.localeCompare(right.name));
  store(TEMPLATES_KEY, nameTemplates.list);
}

export function deleteNameTemplate(name) {
  nameTemplates.list = nameTemplates.list.filter((entry) => entry.name !== name);
  store(TEMPLATES_KEY, nameTemplates.list);
}

/// What the window was last set to.
export const lastRename = () => ({ template: '{date}_{n}', order: 'capture', taken: 'number', ...stored(LAST_KEY, {}) });
export const rememberRename = (choice) => store(LAST_KEY, choice);

// Two names one file system may hold as one: case is not told apart on Windows
// and macOS by default, nor is a composed letter from a decomposed one on macOS.
export const nameKey = (name) => String(name).normalize('NFC').toLowerCase();
const stemKey = (name, caseInsensitive) =>
  caseInsensitive ? nameKey(name) : String(name).normalize('NFC');

// A name part may be 255 bytes, and the longest of the files kept under the
// photo's name adds ".rlxfill". Windows refuses a path past 259 characters.
const encoder = new TextEncoder();
const byteLength = (text) => encoder.encode(text).length;
const onWindows = (path) => /^(?:[A-Za-z]:|[\\/]{2})/.test(path);
const mac = /Mac/.test(globalThis.navigator?.userAgent ?? '');
const folderKey = (folder) => {
  if (onWindows(folder)) return nameKey(folder.replace(/\\/g, '/').replace(/\/$/, ''));
  return mac ? nameKey(folder) : folder;
};

function tooLong(path, name) {
  const longest = `${name}.rlxfill`;
  const full = `${parentDir(path)}/${longest}`;
  return onWindows(path) ? longest.length > 255 || full.length > 259
    : byteLength(longest) > 255 || byteLength(full) >= (mac ? 1024 : 4096);
}
// Default volume case-insensitivity fallback when scope did not probe the folder.
const oneCase = (path) => onWindows(path) || mac;

const byCapture = (left, right) =>
  String(left.capture_ts ?? '').localeCompare(String(right.capture_ts ?? '')) || byName(left, right);
const byName = (left, right) =>
  basename(left.path).localeCompare(basename(right.path), undefined, { numeric: true }) ||
  left.path.localeCompare(right.path);
const ORDERS = { capture: byCapture, name: byName };
export const RENAME_ORDERS = ['capture', 'name', 'given'];

/// The photos to rename, one per RAW and JPEG pair, in the order the counter
/// follows. `scope` is null until the backend has answered.
export function photosToRename(assets, scope, order) {
  const known = new Map((scope?.photos ?? []).map((photo) => [photo.assetId, photo]));
  const ids = new Set(assets.map((asset) => String(asset.asset_id)));
  const photos = assets.map((asset) => {
    const found = known.get(String(asset.asset_id));
    return {
      ...asset,
      path: found?.path ?? asset.path,
      partner: found?.partner ?? null,
      blocked: !scope ? '' : !found || !found.onDisk ? 'offline' : found.indexing ? 'indexing' : '',
    };
  });
  // The RAW names the pair.
  const led = photos.filter((photo) =>
    !photo.partner || !ids.has(photo.partner.assetId) || photo.kind !== 'jpeg');
  return ORDERS[order] ? led.sort(ORDERS[order]) : led;
}

// Every stem the folder already uses: a photo named like another file would be
// taken for its RAW or JPEG, or would share its sidecar.
function stemsOnDisk(names, caseInsensitive) {
  const stems = new Set();
  for (const name of names) {
    const stem = stemKey(name, caseInsensitive).replace(/\.[^.]+$/, '');
    stems.add(stem);
    if (/\.xmp$/i.test(name)) stems.add(stem.replace(/\.[^.]+$/, ''));
  }
  return stems;
}

// The stem as every system can hold it, and the characters that had to change.
function portableStem(raw, tidy) {
  const replaced = [...new Set(raw.match(ILLEGAL) ?? [])].map((char) =>
    char < ' ' ? `U+${char.charCodeAt(0).toString(16).padStart(4, '0')}` : char);
  const trailing = raw.match(/[ .]+$/)?.[0] ?? '';
  if (trailing.includes('.')) replaced.push(t('rename.dot'));
  if (trailing.includes(' ')) replaced.push(t('rename.space'));
  let stem = raw.replace(ILLEGAL, '-');
  // A token without a value leaves its separators behind.
  if (tidy) stem = stem.replace(/[-_ ]{2,}/g, (run) => run[0]).replace(/^[-_ ]+|[-_ ]+$/g, '');
  stem = stem.replace(/^[\s.]+|[\s.]+$/g, '');
  const first = stem.split('.')[0].trimEnd();
  const reserved = RESERVED.has(first.toLowerCase()) ? first : '';
  return { stem: reserved ? `_${stem}` : stem, replaced, reserved };
}

/// The new name of every photo of `photos`, and what is wrong or changed in it:
///   state   'rename', 'same' (it keeps its name), 'blocked' (it cannot be
///           renamed at all) or 'error' (its name is to be fixed first)
///   issue   why, as a key of `rename.issue`
///   suffix  what was added to a name already taken
///   notes   what the name could not say: `missing` tokens, `replaced` characters
export function renamePlan(photos, { template, scope, taken = 'number', facts = {} }) {
  const folders = new Map(Object.entries(scope?.folders ?? {}).map(([path, names]) => [folderKey(path), names]));
  const caseFlags = new Map(
    Object.entries(scope?.caseInsensitiveFolders ?? {}).map(([path, flag]) => [folderKey(path), Boolean(flag)]),
  );
  const used = new Map();
  const batchUsed = new Map();
  const folderCaseInsensitive = (folder, photoPath) => {
    const key = folderKey(folder || '/');
    return caseFlags.has(key) ? caseFlags.get(key) : oneCase(photoPath);
  };
  const usedIn = (folder, caseInsensitive) => {
    const key = folderKey(folder || '/');
    if (!used.has(key)) used.set(key, stemsOnDisk(folders.get(key) ?? [], caseInsensitive));
    if (!batchUsed.has(key)) batchUsed.set(key, new Set());
    return { disk: used.get(key), batch: batchUsed.get(key) };
  };
  return photos.map((photo, index) => {
    const current = basename(photo.path);
    const size = extension(current).length;
    // The extension keeps the case it has on disk.
    const ending = size ? current.slice(-size - 1) : '';
    const row = { photo, current, next: current, stem: stemOf(current), suffix: '', ending, state: 'rename', issue: '', missing: [], replaced: [], reserved: false };
    if (photo.blocked) return { ...row, state: 'blocked', issue: photo.blocked };
    const missing = new Set();
    const raw = expandTokens(template, {
      path: photo.path,
      index,
      captureTs: photo.capture_ts,
      ...facts[photo.asset_id],
    }, missing).normalize('NFC');
    const { stem, replaced, reserved } = portableStem(raw, missing.size > 0);
    Object.assign(row, { stem, replaced, reserved, missing: [...missing], next: `${stem}${ending}` });
    if (!stem) return { ...row, state: 'error', issue: 'empty' };
    const own = stemOf(current);
    if (own.normalize('NFC') === stem) return { ...row, stem: own, next: current, state: 'same' };
    const folder = parentDir(photo.path);
    const caseInsensitive = folderCaseInsensitive(folder, photo.path);
    const { disk, batch } = usedIn(folder, caseInsensitive);
    // On a case-insensitive volume, a case-only rename of the photo's own stem
    // lands via a journaled temp hop unless another photo in this batch claimed it.
    const ownRecase = caseInsensitive && nameKey(own) === nameKey(stem);
    const targetKey = stemKey(stem, caseInsensitive);
    const collides = ownRecase ? batch.has(targetKey) : (disk.has(targetKey) || batch.has(targetKey));
    if (collides) {
      if (taken !== 'number') return { ...row, state: 'error', issue: 'taken' };
      let copy = 2;
      while (disk.has(stemKey(`${stem}-${copy}`, caseInsensitive)) || batch.has(stemKey(`${stem}-${copy}`, caseInsensitive))) {
        copy += 1;
      }
      row.suffix = `-${copy}`;
      row.next = `${stem}${row.suffix}${ending}`;
    }
    const finalKey = stemKey(`${stem}${row.suffix}`, caseInsensitive);
    disk.add(finalKey);
    batch.add(finalKey);
    const partner = photo.partner?.path;
    if (tooLong(photo.path, row.next) ||
        (partner && tooLong(partner, `${stem}${row.suffix}.${extension(partner)}`))) {
      return { ...row, state: 'error', issue: 'long' };
    }
    return row;
  });
}

// The edit on screen is saved under the old name before the file leaves it.
async function settleEditor(assetPaths) {
  const open = normalizePathKey(manualEdit.getState().photoPath);
  if (open && assetPaths.some((path) => normalizePathKey(path) === open)) await flushDevelopAutosave();
}

const failureText = (error) =>
  /foreground pass/.test(String(error)) ? t('rename.busy') : String(error);

/// Renames the rows that change. Resolves to the confirmed renamed asset
/// records, or null when the operation did not run or renamed nothing.
export async function renameRows(rows) {
  const changing = rows.filter((row) => row.state === 'rename');
  try {
    await settleEditor(changing.flatMap(({ photo }) => [photo.path, photo.partner?.path].filter(Boolean)));
    const report = await libraryRenamePhotos(
      changing.map(({ photo, next }) => ({ assetId: String(photo.asset_id), name: next })),
    );
    const confirmed = Array.isArray(report.renamed) ? report.renamed : [];
    const confirmedIds = new Set(confirmed.map((entry) => String(entry.assetId)));
    // Count confirmed photos from the journal's asset IDs: a RAW + JPEG pair
    // counts as one photo and only when both partners are confirmed.
    const confirmedRows = changing.filter(({ photo }) =>
      confirmedIds.has(String(photo.asset_id)) &&
      (!photo.partner || confirmedIds.has(String(photo.partner.assetId))),
    );
    const renamedPhotos = confirmedRows.length;
    const keptPhotos = Math.max(changing.length - renamedPhotos, 0);
    const undo = report.opId && renamedPhotos > 0 && {
      action: t('catalog.fileopsUndo'),
      onaction: () => undoRename(report.opId, { photos: renamedPhotos, files: confirmedIds.size }),
    };
    const done = t('catalog.renamePhotosDone', { count: renamedPhotos });
    const refused = Array.isArray(report.refused) ? report.refused : [];
    if (refused.length || keptPhotos > 0) {
      const keptCount = keptPhotos || refused.length;
      const reason = refused[0] ? ` ${refused[0]}` : '';
      showToast(
        `${renamedPhotos ? `${done}. ` : ''}${t('catalog.renamePhotosKept', { count: keptCount })}${reason}`,
        'warning',
        { ...undo, duration: 12000 },
      );
    } else {
      showToast(done, 'success', { ...undo, duration: 12000 });
    }
    return renamedPhotos > 0 || changing.length === 0 ? confirmed : null;
  } catch (error) {
    showToast(failureText(error), 'error');
    return null;
  }
}

async function undoRename(opId, expected = null) {
  try {
    await settleEditor([manualEdit.getState().photoPath]);
    const report = await libraryFileopsUndo(opId);
    const restoredCount =
      expected && expected.files > 0 && report.photosMoved === expected.files
        ? expected.photos
        : report.photosMoved;
    const message = t('rename.undone', { count: restoredCount });
    showToast(
      report.photosFailed ? `${message} ${t('catalog.renamePhotosKept', { count: report.photosFailed })}` : message,
      report.photosFailed ? 'warning' : 'success',
    );
  } catch (error) {
    showToast(failureText(error), 'error');
  }
}
