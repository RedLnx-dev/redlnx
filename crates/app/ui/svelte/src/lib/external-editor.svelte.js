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

// The outside editor photos are handed to. Each gets a 16-bit TIFF with its
// develop in it, written beside the photo and stacked on top of it; what is
// saved there is taken in when RedLnx comes back to the front.

import { invoke } from '../../core/tauri.js';
import { flushDevelopAutosave } from '../../features/manual-edit/autosave.js';
import { basename } from '../../shared/path.js';
import { libraryAssetDetails, libraryAssetDetailsForPath, previewVariantId, showToast, t } from './library-bridge.js';
import { isUnavailable } from './library/library-availability.svelte.js';
import { bumpLibraryData } from './library/library-filter.svelte.js';
import { createStack } from './library/photo-merge.js';
import { isEditablePhoto } from './library/photo-menu.js';

const HANDED_KEY = 'redlnx.externalEditor.files';
const HANDED_MAX = 50;
const BATCH_MAX = 10;
// `reachable`: whether the app can start another program at all.
const editor = $state({ path: '', installed: [], reachable: true });
// Asked for once the app has settled: the photo menu offers them by name.
const LOOK_AFTER_MS = 4000;
let handed = readHanded();
let busy = false;
let refreshing = false;

function readHanded() {
  try {
    const stored = JSON.parse(localStorage.getItem(HANDED_KEY) || '[]');
    return Array.isArray(stored) ? stored.filter((entry) => entry?.id).slice(-HANDED_MAX) : [];
  } catch {
    return [];
  }
}

function saveHanded() {
  try {
    localStorage.setItem(HANDED_KEY, JSON.stringify(handed));
  } catch (error) {
    showToast(String(error), 'warning');
  }
}

async function refreshFiles() {
  if (refreshing || !handed.length) return;
  refreshing = true;
  try {
    const stamps = await invoke('library_refresh_files', {
      assetIds: handed.map(({ id }) => id),
      stamps: Object.fromEntries(handed.filter((entry) => entry.stamp).map(({ id, stamp }) => [id, stamp])),
    });
    const saved = [];
    for (const entry of handed) {
      if (stamps[entry.id] && stamps[entry.id] !== entry.stamp) {
        entry.stamp = stamps[entry.id];
        saved.push(entry.id);
      }
    }
    if (saved.length) saveHanded();
    // Develop holds the pixels it decoded: an open copy has to be read again.
    for (const id of saved) {
      const path = (await libraryAssetDetails(id))?.path;
      if (path) window.dispatchEvent(new CustomEvent('redlnx:photo-file-saved', { detail: { path } }));
    }
  } catch (error) {
    showToast(String(error), 'warning');
  } finally {
    refreshing = false;
  }
}

void invoke('get_runtime_settings')
  .then((settings) => (editor.path = settings?.externalEditor || ''))
  .catch((error) => showToast(String(error), 'error'));
setTimeout(() => {
  void invoke('installed_external_editors')
    .then((paths) => {
      editor.reachable = Boolean(paths);
      editor.installed = (paths ?? []).sort(byUse);
    })
    .catch((error) => console.warn('[external-editor] programs not listed', error));
}, LOOK_AFTER_MS);
void refreshFiles();
window.addEventListener('focus', refreshFiles);

// The one a photo is handed to most often first, the newest of its versions
// before the others.
const BY_USE = [/photoshop/i, /affinity/i, /gimp/i, /krita/i];
const rank = (path) => {
  const at = BY_USE.findIndex((name) => name.test(path));
  return at < 0 ? BY_USE.length : at;
};
const byUse = (one, other) =>
  rank(one) - rank(other) || other.localeCompare(one, undefined, { numeric: true });

export function externalEditorName(path = editor.path || editor.installed[0] || '') {
  const photoshop = path.match(/Photoshop[^\\/]*?(\d{4})/i);
  if (photoshop) return `Photoshop ${photoshop[1]}`;
  const name = basename(path).replace(/\.(exe|app|desktop)$/i, '');
  if (/\.desktop$/i.test(path)) return name.split('.').at(-1).replace(/[_-]gimp$/i, '');
  if (/^photo$/i.test(name) && /affinity/i.test(path)) return 'Affinity Photo';
  return name;
}

export const externalEditorPath = () => editor.path;

export const canStartPrograms = () => editor.reachable;

export async function chooseExternalEditor(candidate = null) {
  try {
    const path = await invoke('choose_external_editor', { candidate });
    if (path) editor.path = path;
    return Boolean(path);
  } catch (error) {
    showToast(String(error), 'error');
    return false;
  }
}

async function editorFile(asset) {
  const path = await invoke('render_for_editor', { photo: asset.path });
  const report = await invoke('library_import_paths', { paths: [path] });
  const copy = await libraryAssetDetailsForPath(path);
  if (report.failed || !copy?.asset_id) throw new Error(t('catalog.editInImportFailed', { path }));
  const original = asset.asset_id ? asset : await libraryAssetDetailsForPath(asset.path);
  if (!original?.asset_id) throw new Error(t('catalog.editInImportFailed', { path: asset.path }));
  await createStack(copy, [copy, original]);
  handed = [...handed, { id: copy.asset_id, source: original.asset_id }].slice(-HANDED_MAX);
  saveHanded();
  return { copy, original };
}

export const canEditExternally = (assets) => editor.reachable && assets.length > 0 && assets.every((asset) =>
  asset?.path && isEditablePhoto(asset) && !isUnavailable(asset) && !previewVariantId(asset));

// `onplaced(copy, original)`: a view that holds its own rows puts the copy in
// the place of the photo it is now stacked on.
export async function editExternally(assets, { choose = null, reopen = null, onplaced = null } = {}) {
  if (busy || !canEditExternally(assets)) return;
  if (assets.length > BATCH_MAX) {
    showToast(t('catalog.editInLimit', { count: BATCH_MAX }), 'warning');
    return;
  }
  busy = true;
  try {
    if (choose !== null && !(await chooseExternalEditor(choose || null))) return;
    if (!editor.path && !(await chooseExternalEditor(editor.installed[0] ?? null))) return;
    editor.path = await invoke('check_external_editor');
    await flushDevelopAutosave();
    if (!reopen) showToast(t('catalog.editInPreparing', { name: externalEditorName() }), 'info');
    for (const asset of assets) {
      let copy;
      if (reopen) copy = await libraryAssetDetails(reopen);
      else {
        const made = await editorFile(asset);
        copy = made.copy;
        onplaced?.(copy, made.original);
      }
      await invoke('open_in_external_editor', { path: copy.path });
    }
  } catch (error) {
    showToast(t('catalog.editInFailed', { name: externalEditorName(), error: String(error?.message ?? error) }), 'error');
  } finally {
    busy = false;
    bumpLibraryData();
  }
}

export function externalEditEntries(assets, onplaced = null) {
  if (!canEditExternally(assets)) return null;
  const name = externalEditorName();
  const id = assets.length === 1 && assets[0].asset_id;
  const copy = id && handed.findLast((entry) => entry.id === id || entry.source === id);
  const programs = editor.installed.filter((path) => path !== (editor.path || editor.installed[0]));
  const browse = () => void editExternally(assets, { choose: '', onplaced });
  return {
    label: name && t('catalog.editIn', { name }),
    run: () => void editExternally(assets, { onplaced }),
    reopenLabel: name && copy && t('catalog.editInReopen', { name }),
    reopen: () => void editExternally(assets, { reopen: copy.id }),
    browse,
    // None: the row that would open them picks a program itself.
    programs: programs.length > 0 && [
      programs.map((path) => ({
        id: path,
        label: externalEditorName(path),
        onselect: () => void editExternally(assets, { choose: path, onplaced }),
      })),
      [{ id: 'browse', label: t('catalog.editInBrowse'), onselect: browse }],
    ],
  };
}
