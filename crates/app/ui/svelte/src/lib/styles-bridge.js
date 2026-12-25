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

import { invoke, fileSrc as assetSrc } from '../../core/tauri.js';
import { isCoverImagePath } from '../../features/packs/detail.helpers.js';
import { basename as pathBasename, extension as pathExtension } from '../../shared/path.js';
import { loadPhotoPreviews, PreviewPurpose } from '../../shared/previews.js';
import { t } from './i18n.js';

export { coreStore } from './store-bridge.js';
export { invoke };

// A replaced cover keeps its file (covers/<style id>.jpg), and the webview keeps
// showing the image it already loaded from that URL: a cover changed in this
// session is asked for again under its revision.
const coverRevisions = new Map();
const reviseCover = (style) => style?.preview_image_path && coverRevisions.set(style.preview_image_path, Date.now());

export function fileSrc(path) {
  const src = assetSrc(path);
  const revision = coverRevisions.get(path);
  return src && revision ? `${src}?v=${revision}` : src;
}

export { t };

export { computeToneBars, styleGenreKey } from '../../features/packs/visuals.js';
export { displayGenre, isCoverImagePath } from '../../features/packs/detail.helpers.js';
export { resolveThumbnail } from '../../shared/thumbnails.js';
export { renderStyleSample, sampleInfo } from '../../features/post/style-samples.js';
export { POST_PREVIEW_THUMBNAIL_SIZE } from '../../features/post/preview.constants.js';
export { basename, extension } from '../../shared/path.js';
export { showToast } from '../../shared/toast.js';

const emit = (name, detail) => window.dispatchEvent(new CustomEvent(name, detail ? { detail } : undefined));

export const loadStyleDetail = (styleId) => invoke('get_style_detail', { styleId });

export const pickPhotos = () => invoke('select_photo_files');

export const renderViewerPreview = (paths) => loadPhotoPreviews(paths, PreviewPurpose.Viewer);

export const refreshStyles = () => emit('redlnx:packs-refresh');

export async function renameBundle(styleId, newName) {
  await invoke('rename_style_bundle', { styleId, newName });
  refreshStyles();
}

export const STYLE_IMPORT_EXTENSIONS = ['redlnxstyle', 'xmp', 'lrtemplate'];

export async function pickStyleImportFiles(extensions = STYLE_IMPORT_EXTENSIONS) {
  const picked = await window.__TAURI__?.dialog?.open?.({
    multiple: true,
    directory: false,
    filters: [{ name: 'Style packs, LR presets & LUTs', extensions }],
  });
  if (!picked) return [];
  return Array.isArray(picked) ? picked : [picked];
}

export async function importStyleFiles(paths) {
  const outcomes = [];
  for (const raw of paths || []) {
    const path = typeof raw === 'string' ? raw : raw?.path;
    if (!path) continue;
    const file = pathBasename(path);
    try {
      if (pathExtension(path) === 'redlnxstyle') {
        const result = await invoke('import_style_pack', { path });
        outcomes.push({
          file,
          status: result.updated ? 'updated' : result.duplicate ? 'duplicate' : 'imported',
          name: result.name,
        });
      } else {
        const result = await invoke('import_lr_preset', { path });
        outcomes.push({
          file,
          status: result.duplicate ? 'duplicate' : 'imported',
          name: result.manifest?.name,
        });
      }
    } catch (error) {
      outcomes.push({ file, status: 'error', error: String(error) });
    }
  }
  if (outcomes.some((outcome) => outcome.status !== 'error')) refreshStyles();
  return outcomes;
}

/// A folder of develop presets: one row per preset file, imported, already
/// present or refused, with what RedLnx approximates.
export async function importLrPresetFolder() {
  const folder = await window.__TAURI__?.dialog?.open?.({ multiple: false, directory: true });
  if (!folder) return null;
  return importLrPresetFolderAt(typeof folder === 'string' ? folder : folder.path);
}

export async function importLrPresetFolderAt(path) {
  const rows = await invoke('import_lr_preset_folder', { path });
  if (rows.some((row) => row.status === 'imported')) refreshStyles();
  return rows.map((row) => ({
    file: row.file,
    name: row.name,
    status: row.status === 'rejected' ? 'error' : row.status,
    error: row.reason,
    approximations: row.approximations,
  }));
}

/// Whether a dropped path is one of the kinds [`importStylePaths`] takes; one
/// without an extension is a folder of presets.
export function isStylePath(path) {
  const kind = pathExtension(path);
  return !kind || kind === 'cube' || STYLE_IMPORT_EXTENSIONS.includes(kind);
}

/// Exported styles, presets, folders of presets and LUTs, each sent where its
/// extension says: one row per file.
export async function importStylePaths(paths) {
  const rows = await importStyleFiles(paths.filter((path) => STYLE_IMPORT_EXTENSIONS.includes(pathExtension(path))));
  for (const path of paths) {
    const kind = pathExtension(path);
    if (STYLE_IMPORT_EXTENSIONS.includes(kind)) continue;
    const file = pathBasename(path);
    try {
      if (kind === 'cube') {
        const lut = await importCubeLut(path);
        rows.push({ file, name: lut.label, status: lut.duplicate ? 'duplicate' : 'imported' });
      } else if (!kind) {
        rows.push(...((await importLrPresetFolderAt(path)) || []));
      } else {
        rows.push({ file, status: 'error', error: t('styles.importUnknown') });
      }
    } catch (error) {
      rows.push({ file, status: 'error', error: String(error) });
    }
  }
  return rows;
}

/// Save the paste controls `selection` names of a develop as a preset beside the
/// imported ones. Resolves to whether the same settings were there already.
export async function saveDevelopPreset(name, group, adjustments, selection) {
  const { duplicate } = await invoke('save_develop_preset', { name, group, adjustments, selection });
  if (!duplicate) refreshStyles();
  return duplicate;
}

export async function exportStyleAsPack(styleId) {
  const destDir = await invoke('select_folder');
  if (!destDir) return null;
  return invoke('export_style_as_pack', {
    source: { type: 'style_id', value: styleId },
    destDir,
  });
}

export async function deleteBundles(styleIds) {
  for (const styleId of styleIds) await invoke('delete_style_bundle', { styleId });
  refreshStyles();
}

export async function pickAndSetCover(styleId) {
  if (!styleId) return false;
  const photoPath = await invoke('select_cover_image_file');
  if (!photoPath || !isCoverImagePath(photoPath)) return false;
  reviseCover(await invoke('update_style_preview_image', { styleId, previewImagePath: photoPath }));
  refreshStyles();
  return true;
}

/// Each trained style ({ id, candidates }) wears a photo it learned from: the
/// first of the training's cover candidates that renders, at the viewer's size.
export async function coverFromTraining(styles) {
  let covered = false;
  for (const style of styles) {
    for (const path of style.candidates || []) {
      const [photo] = await loadPhotoPreviews([path], PreviewPurpose.Viewer, true);
      if (!photo?.bytes?.length) continue;
      reviseCover(await invoke('set_style_cover_from_bytes', { styleId: style.id, bytes: Array.from(photo.bytes) }));
      covered = true;
      break;
    }
  }
  if (covered) refreshStyles();
}

/// The photos a style was trained on, each `{ path, asset_id }`.
export const loadStyleSet = (styleId) => invoke('get_style_set_photos', { styleId });

/// The style wears a photo of its set at the viewer's size: the catalog's
/// stored preview of it, or the photo's own when the catalog does not hold it.
export async function setCoverFromSet(styleId, photo) {
  let bytes;
  if (photo.asset_id) {
    bytes = await invoke('library_preview_large', { assetId: photo.asset_id });
  } else {
    const [row] = await loadPhotoPreviews([photo.path], PreviewPurpose.Viewer, true);
    if (row.error) throw new Error(row.error);
    bytes = row.bytes;
  }
  reviseCover(await invoke('set_style_cover_from_bytes', { styleId, bytes: Array.from(new Uint8Array(bytes)) }));
  refreshStyles();
}

/// Styles, Edit: the correction saved on the style; `null` restores it as trained.
export async function setStyleEdit(styleId, edit) {
  const saved = await invoke('set_style_edit', { styleId, edit });
  refreshStyles();
  return saved;
}

/// A `.cube` joins the films; the develop drawer reloads them on the event.
export async function importCubeLut(path) {
  const imported = await invoke('import_cube_lut', { path });
  emit('redlnx:looks-imported');
  return imported;
}

export async function createVariant({ styleId, variantName, previewImagePath, deltas }) {
  const d = deltas || {};
  const created = await invoke('create_style_variant', {
    styleId,
    variantName,
    previewImagePath: previewImagePath || null,
    exposureDelta: Number(d.exposure || 0),
    contrastDelta: Math.round(Number(d.contrast || 0)),
    saturationDelta: Math.round(Number(d.saturation || 0)),
    highlightsDelta: Math.round(Number(d.highlights || 0)),
    shadowsDelta: Math.round(Number(d.shadows || 0)),
    vibranceDelta: Math.round(Number(d.vibrance || 0)),
    clarityDelta: Math.round(Number(d.clarity || 0)),
    textureDelta: Math.round(Number(d.texture || 0)),
  });
  refreshStyles();
  return created;
}

export function onStylesData(run) {
  window.addEventListener('redlnx:packs-data', run);
  window.addEventListener('redlnx:home-data', run);
  return () => {
    window.removeEventListener('redlnx:packs-data', run);
    window.removeEventListener('redlnx:home-data', run);
  };
}
