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

// One function per backend command, so views never touch `window.__TAURI__`.
// Develop-session calls go through renderSession.js instead.

import { invoke } from '../../core/tauri.js';

function requireInvoke() {
  if (!invoke) {
    throw new Error('Tauri runtime not available — manual-edit screen needs the desktop shell.');
  }
  return invoke;
}

export function suggestRetouchSource(center, radius, transform) {
  return requireInvoke()('suggest_retouch_source', { center, radius, transform });
}

export function retouchFrame(width, height, transform) {
  return requireInvoke()('retouch_frame', { width, height, transform });
}

export function detectRedEyes(transform) {
  return requireInvoke()('detect_red_eyes', { transform });
}

export function prepareDepthMap() {
  return requireInvoke()('prepare_depth_map');
}

/// Native-resolution JPEG of the open photo through the export chain; resolves
/// to the written path.
export function exportCurrentJpg(
  outPath,
  adjustments,
  lrSeamV1,
  options = {},
) {
  const args = { outPath, adjustments, ...options };
  args.lrSeamV1 = Boolean(lrSeamV1);
  return requireInvoke()('export_current_jpg', args);
}

export function lrSeamReport(adjustments) {
  return requireInvoke()('lr_seam_report', { adjustments });
}

// `x`, `y` are fractions of the displayed photo; the backend inverts geometry
// and EXIF and returns the solution plus the linear 5×5 source patch.
// `nativeFrame` is required for native clicks, optional on the raster path.
export function pickWbSample(x, y, state, nativeFrame = null) {
  return requireInvoke()('pick_wb_sample', {
    x, y, photoPath: state.photoPath, adjustments: state.adjustments, lrSeamV1: !!state.lrSeamV1,
    frameGeneration: nativeFrame?.generation ?? null,
    frameCoherenceId: nativeFrame?.coherenceId ?? null,
  });
}

// A bounded 15×15 display-ready GPU ROI, never a full-frame readback.
export function sampleNativeWbRoi(x, y, photoPath) {
  return requireInvoke()('sample_native_wb_roi', { photoId: photoPath, x, y });
}

// The edit a Point Color or Skin Tone request belongs to, as the render
// session receives it.
function pointColorEdit(state) {
  return {
    photoPath: state.photoPath,
    adjustments: state.adjustments,
    lrSeamV1: !!state.lrSeamV1,
    cropTool: !!state.cropTool,
    cropWindow: state.cropWindow,
  };
}

export function pickNativePointColor(x, y, maskId, state, selection = false) {
  return requireInvoke()('pick_native_point_color', { x, y, maskId, selection, edit: pointColorEdit(state) });
}

/// The develop carried into colour mode `target` (`Classic`, `Perceptual`,
/// `Colorist`), whole.
export function switchColourMode(target, state) {
  return requireInvoke()('switch_colour_mode', { target, edit: pointColorEdit(state) });
}

export function pickDepth(x, y, depthRef, state) {
  return requireInvoke()('pick_depth', { x, y, depthRef, edit: pointColorEdit(state) });
}

export function pointColorChart(sample) {
  return requireInvoke()('point_color_chart', { sample });
}

function bytesOf(payload) {
  return payload instanceof ArrayBuffer ? new Uint8Array(payload) : Uint8Array.from(payload ?? []);
}

/// Colour field and lightness strip of a sample's selection, as drawn by the
/// operator's own membership.
export async function pointColorField(sample) {
  const bytes = bytesOf(await requireInvoke()('point_color_field', { sample }));
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const width = view.getUint16(0, true);
  const height = view.getUint16(2, true);
  const stripHeight = view.getUint16(4, true);
  let offset = 6;
  const take = (length) => bytes.subarray(offset, (offset += length));
  return {
    field: { width, height, rgb: take(width * height * 3), weight: take(width * height) },
    strip: { width: 1, height: stripHeight, rgb: take(stripHeight * 3), weight: take(stripHeight) },
  };
}

/// The open photo's colours at the Colorist's input, linear Rec.2020, with the
/// render's matrices from Rec.2020 to AP1 and to Rec.709 (row-major).
export async function coloristWheelColours(state) {
  const bytes = bytesOf(await requireInvoke()('colorist_wheel_colours', { edit: pointColorEdit(state) }));
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const width = view.getUint32(0, true);
  const height = view.getUint32(4, true);
  const floats = new Float32Array(bytes.slice(8).buffer);
  return {
    width,
    height,
    toAp1: floats.subarray(0, 9),
    to709: floats.subarray(9, 18),
    pixels: floats.subarray(18, 18 + width * height * 3),
  };
}

/// The Colorist's six AP1 vertices, R Y G C B M, and where `colorist` moves
/// them: `{ cardinal, moved }`. No render.
export function coloristWheelVertices(colorist) {
  return requireInvoke()('colorist_wheel_vertices', { colorist: colorist ?? null });
}

/// Where a sample acts inside its mask, in the displayed geometry, plus the
/// source lightness for the parts it leaves.
export async function pointColorRangeMap(maskId, sample, state) {
  return rangeView(
    await requireInvoke()('point_color_range_map', { maskId, sample, edit: pointColorEdit(state) }),
  );
}

/// A mask's own selection, a top-level mask or a component, packed like the
/// range view.
export async function maskSelectionMap(maskId, state) {
  return rangeView(await requireInvoke()('mask_selection_map', { maskId, edit: pointColorEdit(state) }));
}

function rangeView(payload) {
  const bytes = bytesOf(payload);
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const width = view.getUint32(0, true);
  const height = view.getUint32(4, true);
  const size = width * height;
  return {
    width,
    height,
    weights: bytes.subarray(8, 8 + size),
    lightness: bytes.subarray(8 + size, 8 + 2 * size),
  };
}

/// The render's own chroma-by-EV curve for a zone set, with each zone's
/// footprint.
export function tonalZoneProfile(zones) {
  return requireInvoke()('tonal_zone_profile', { zones });
}

/// Share of the open photo at each EV the tonal zones act on (empty until a
/// frame has settled).
export function tonalZoneHistogram() {
  return requireInvoke()('tonal_zone_histogram');
}

export function skinToneStatus(maskId, sampleId, state) {
  return requireInvoke()('skin_tone_status', {
    maskId,
    sampleId: sampleId ?? null,
    edit: pointColorEdit(state),
  });
}

export function skinMatchStatus(maskId, _sampleId, state) {
  return requireInvoke()('skin_match_status', {
    maskId,
    edit: pointColorEdit(state),
  });
}

export function autoWhiteBalance(state, mode) {
  return requireInvoke()('auto_white_balance', {
    photoPath: state.photoPath, adjustments: state.adjustments, lrSeamV1: !!state.lrSeamV1, mode,
  });
}

/// Measure the frame of a photographed negative: resolves to the whole
/// `film_negative` settings, rejects when the frame is not a negative.
export function filmNegativeAuto(state) {
  return requireInvoke()('film_negative_auto', {
    photoPath: state.photoPath, adjustments: state.adjustments,
  });
}

/// The `film_negative` of the open photo and of the photos at `roll` measured as
/// one film, by path; the photos that are no frame of it are left out.
export function filmNegativeRoll(state, roll) {
  return requireInvoke()('film_negative_roll', {
    photoPath: state.photoPath, adjustments: state.adjustments, roll,
  });
}

/// The film stock the open photo is a negative of ("Color", "BlackAndWhite"),
/// or null.
export function detectFilmNegative(photoPath) {
  return requireInvoke()('film_negative_detect', { photoPath });
}

/// The picture inside the film border, { left, top, right, bottom, angle } in
/// the units of the crop and the rotation; null without a border.
export function filmNegativeFrame(state) {
  return requireInvoke()('film_negative_frame', {
    photoPath: state.photoPath, adjustments: state.adjustments,
  });
}

/// The negative's densities per channel, { origin, low, high, bins }.
export function filmNegativeScope(state) {
  return requireInvoke()('film_negative_scope', {
    photoPath: state.photoPath, adjustments: state.adjustments,
  });
}

/// The film base under a point of the displayed photo, as { base }; same
/// coordinates and frame key as `pickWbSample`.
export function pickFilmNegativeBase(x, y, state, nativeFrame = null) {
  return requireInvoke()('film_negative_pick_base', {
    x, y, photoPath: state.photoPath, adjustments: state.adjustments,
    frameGeneration: nativeFrame?.generation ?? null,
    frameCoherenceId: nativeFrame?.coherenceId ?? null,
  });
}

/// Resolves to { adjustments, stamp }: the develop and what the history keeps
/// of the Auto once `recordAutoDevelop` is told it is on the photo. With
/// `white` false the Auto leaves the white as `state` has it (unless `overlay`
/// is `'tasteWithWhite'`, which nudges the wand's neutral white by onboarding
/// warmth). `overlay`: `null` (pure neutral normalization), `'personal'`
/// (Personal Base), `'taste'` or `'tasteWithWhite'` (onboarding Your look).
export function autoDevelop(state, white, overlay = null) {
  return requireInvoke()('auto_develop', {
    photoPath: state.photoPath,
    adjustments: state.adjustments,
    lrSeamV1: !!state.lrSeamV1,
    white,
    overlay,
  });
}

export function recordAutoDevelop(photoPath, adjustments, stamp) {
  return requireInvoke()('record_auto_develop', { photoPath, adjustments, stamp });
}

/// Presets, RedLnx looks and the DCPs matching the photo's EXIF (all DCPs with
/// `all: true`). `active` is the whole `camera_profile` value, matched by enum.
/// Resolves to { options, totalDcp, activeId, neutralId, defaultId, preselectId }.
export function listCameraProfileOptionsSmart({
  make,
  model,
  active,
  shot,
  filmSimulation,
  all,
} = {}) {
  return requireInvoke()('list_camera_profile_options', {
    make: make || null,
    model: model || null,
    active: active ?? null,
    shot: shot ?? null,
    filmSimulation: filmSimulation ?? null,
    all: !!all,
  });
}

/// Copy source for the library grid: the photo's current develop state
/// (parsed sidecar, or the fresh develop base when it has none), or the
/// virtual copy's when `variantId` names one.
export function readPhotoSettings(path, variantId = null) {
  return requireInvoke()('read_photo_settings', { path, variantId });
}

/// Pure partial merge for the single open photo: only the chosen groups move
/// from `src` onto `dest`; the caller dispatches the result through the store.
export function mergePasteSettings(dest, src, groups, path = null) {
  return requireInvoke()('merge_paste_settings', { dest, src, groups, path });
}

/// Paste onto a selection through the journaled batch writer. `photos` =
/// [{ id, path }]. Resolves to the commit's per-photo recap (BatchReport).
export function pasteSettingsBatch(photos, src, groups, films) {
  return requireInvoke()('paste_settings_batch', { photos, src, groups, films });
}

/// Propose levelling `paths` onto the open photo `guide` (unsaved state
/// `guideAdjustments`). Writes nothing; resolves to { kind: 'plan', plan,
/// heteroWarning, photos } or { kind: 'multiEnvironment', groups }.
export function setMatchPropose(paths, guide, guideAdjustments) {
  return requireInvoke()('set_match_propose', { paths, guide, guideAdjustments });
}

/// One proposed photo as the match will write it; resolves to a JPEG path.
export function setMatchPreview(path, adjustments) {
  return requireInvoke()('set_match_preview', { path, adjustments });
}

/// Load an extracted look (`alter_ego.json` + its `.cube` files) globally;
/// resolves to StyleLookInfo.
export function loadStyleLook(path) {
  return requireInvoke()('load_style_look', { path });
}

/// Forget the loaded look; develop renders go back to mood-only / plain.
export function clearStyleLook() {
  return requireInvoke()('clear_style_look');
}

/// The loaded look summary, or null.
export function getStyleLookInfo() {
  return requireInvoke()('get_style_look_info');
}

/// Read back the XMP-loaded baseline (or default if no XMP) for the
/// "Reset to XMP" button.
export function loadXmpSidecar() {
  return requireInvoke()('load_xmp_sidecar');
}

/// Back to the default adjustments; touches neither session nor sidecar.
export function resetPhotoAdjustments() {
  return requireInvoke()('reset_photo_adjustments');
}

/// Save the develop of the loaded RAW; resolves to its XMP sidecar's path, or
/// to '' when only the catalog took it (the sidecar is listed in System status).
export function saveXmpSidecar(adjustments, expectedPhotoPath = null) {
  return requireInvoke()('save_xmp_sidecar', { adjustments, expectedPhotoPath });
}

export function developHistory() {
  return requireInvoke()('develop_history');
}

export function nameDevelopVersion(name, adjustments, expectedPhotoPath) {
  return requireInvoke()('name_develop_version', { name, adjustments, expectedPhotoPath });
}

/// A null `name` takes the version off the list.
export function labelDevelopVersion(stepId, name, expectedPhotoPath) {
  return requireInvoke()('label_develop_version', { stepId, name, expectedPhotoPath });
}

export function listPhotoVariants() {
  return requireInvoke()('list_photo_variants');
}

export function activatePhotoVariant(variantId, expectedPhotoPath, historyAdjustments = []) {
  return requireInvoke()('activate_photo_variant', { variantId, expectedPhotoPath, historyAdjustments });
}

export function createPhotoVariant(label, adjustments) {
  return requireInvoke()('create_photo_variant', { label, adjustments });
}

export function duplicatePhotoVariant(variantId, label) {
  return requireInvoke()('duplicate_photo_variant', { variantId, label });
}

export function renamePhotoVariant(variantId, label) {
  return requireInvoke()('rename_photo_variant', { variantId, label });
}

export function savePhotoVariant(variantId, adjustments, expectedPhotoPath = null, mirrorXmp = false) {
  return requireInvoke()('save_photo_variant', { variantId, adjustments, expectedPhotoPath, mirrorXmp });
}

export function deletePhotoVariant(variantId) {
  return requireInvoke()('delete_photo_variant', { variantId });
}

export function getMaskPreview(maskId, maskKind, density, invert, includeWeights, transform) {
  return requireInvoke()('get_mask_preview', {
    maskId,
    maskKind,
    density,
    invert,
    includeWeights,
    transform,
  });
}

/// What a click at `point` (fractions of the displayed frame) would select,
/// as a displayed-frame weight map `{ width, height, weights }`, or null.
export function clickHoverPreview(point) {
  return requireInvoke()('click_hover_preview', { point });
}
/// The hover of a prompt of several points: what that click would select.
export function clickHoverPoints(points) {
  return requireInvoke()('click_hover_preview', { points });
}
/// Encode the displayed photo for the hover while the GPU is idle.
export function clickPrewarm() {
  return requireInvoke()('click_prewarm');
}
/// Select the person under a click. `points` are fractions of the displayed
/// frame; Rust inverts the geometry chain (crop, straighten, perspective,
/// flips, EXIF) and mints the mask id. Returns `{ maskId, coverage, ... }`.
export function createClickSelection(points, selectionBox) {
  return requireInvoke()('create_click_selection', {
    points,
    selectionBox: selectionBox ?? null,
  });
}

/// Bind each `[from, to]` selection's raster to the duplicate `to`.
export function copyMaskSelections(photoPath, pairs) {
  return requireInvoke()('copy_mask_selections', { photoPath, pairs });
}

export function uploadBrushRaster(maskId, width, height, weights, photoPath) {
  return requireInvoke()('upload_brush_raster', {
    photoPath,
    maskId,
    width,
    height,
    weights: Array.from(weights),
  });
}


/// Loaded look packs (bundled + user): `[{ key, label, pack, attribution }]`.
export function listLookPacks() {
  return requireInvoke()('list_look_packs');
}

/// Pin the active look pack by key (null/'' clears); applied after the
/// adjustments on the next render.
export function setActiveLookPack(key) {
  return requireInvoke()('set_active_look_pack', { key: key || null });
}

// An imported preset changes only the controls it carries: the backend lays
// them over `currentAdjustments`.
export function activateImportedStyle(styleId, intensity = 100, currentAdjustments = null) {
  return requireInvoke()('activate_imported_style_look', { styleId, intensity, currentAdjustments });
}

export function planStyleForPhotos(styleId, photos, styleStrength = 100) {
  return requireInvoke()('plan_import_apply', { styleId, photos, styleStrength });
}

// The photographer's plan for the job the photo belongs to, or null when no
// style is trained. `styleName` is the trained style chosen; `personal` is
// true when the plan is their imprint over all the styles instead.
export function planSmartForPhotos(photos) {
  return requireInvoke()('plan_smart_apply', { photos });
}

/// What a style predicted for the photo now open, so learning and training
/// know the develop came from the style until the user changes it. `smart`
/// is true when the Auto chose the style, not the user.
export function recordStylePrediction(plan, smart = false) {
  return requireInvoke()('record_style_prediction', { plan, smart });
}

/// Film-look carousel strip: one mini develop of the current base, then each
/// requested pack LUT applied on it ('' = the look-free develop). Returns
/// { baseMs, thumbs: [{ key, jpeg, lookMs }] } with jpeg as byte arrays.
export function renderLookPackThumbnails(keys, adjustments, lrSeamV1) {
  const args = { keys, adjustments };
  args.lrSeamV1 = Boolean(lrSeamV1);
  return requireInvoke()('render_look_pack_thumbnails', args);
}

/// Copy a `.cube` file into RedLnx as a film: the one at `path`, or the one
/// picked in the dialog. Resolves to { key, label, duplicate }, or null when
/// the picker is dismissed; a file
/// RedLnx cannot render honestly rejects with the reason.
export async function importCubeLut(path = null) {
  const picked = path ?? await window.__TAURI__?.dialog?.open?.({
    multiple: false,
    directory: false,
    filters: [{ name: '3D LUT', extensions: ['cube'] }],
  });
  if (!picked) return null;
  return requireInvoke()('import_cube_lut', { path: typeof picked === 'string' ? picked : picked.path });
}

/// Fit the open photo's colour onto the reference photo and store the cube as
/// a film. Resolves to { kind: 'matched', key, label } or
/// { kind: 'tooDifferent', sourceShare, referenceShare }; the photo is not
/// changed until the caller applies the key.
export function referenceColourMatch(path, adjustments, reference) {
  return requireInvoke()('reference_colour_match', { path, adjustments, reference });
}

/// Convert a Uint8Array of JPEG bytes to a data URL for <img>.
export function jpegBytesToDataUrl(bytes) {
  let binary = '';
  const len = bytes.byteLength;
  for (let i = 0; i < len; i++) binary += String.fromCharCode(bytes[i]);
  return `data:image/jpeg;base64,${btoa(binary)}`;
}
