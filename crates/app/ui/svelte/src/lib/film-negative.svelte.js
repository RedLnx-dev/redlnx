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

// Film negatives: which photos show the tool, and the inversion every surface
// (the Film negative section, its Smart tile, Auto) runs.
import {
  detectFilmNegative, filmNegativeAuto, filmNegativeFrame, filmNegativeRoll, pasteSettingsBatch,
} from '../../features/manual-edit/api.js';
import { showToast } from '../../shared/toast.js';
import { undoBatchApply } from './batch-bridge.js';
import { resolveCrop } from './crop-apply.js';
import { requestOnEdit } from './edit-request.js';
import { isFilmstripCopy } from './filmstrip-scope.js';
import { GLIDE } from './glide-meta.js';
import { t } from './i18n.js';
import { manualEdit } from './store-bridge.js';
import { traySelectionAssets } from './tray-selection.svelte.js';

/// `asked` is the photo the tool was called on by hand.
export const film = $state({ asked: null, busy: false });

/// The narrowest a channel's levels get, in density.
export const LEAST_RANGE = 0.15;

/// A scanner file: a TIFF or DNG that carries no exposure.
export const isScan = ({ photoPath, baseAdjustments: file }) =>
  /\.(tiff?|dng)$/i.test(photoPath) && Boolean(file) && !file.exposure_time && !file.aperture;

/// On, with levels measured: without them the inversion leaves the photo as it is.
export const isInverted = (state) => {
  const settings = state?.adjustments?.film_negative;
  return Boolean(settings?.enabled) && settings.white[1] > 0;
};

/// Whether the tool shows on the open photo: a scan, an inverted photo, or one
/// it was called on.
export const filmShown = (state) =>
  Boolean(state.adjustments)
  && (isScan(state) || Boolean(state.adjustments.film_negative?.enabled) || film.asked === state.photoPath);

/// Calls the tool on the open photo and inverts it, or takes the inversion off.
export async function toggleFilmNegative() {
  const state = manualEdit.getState();
  if (!state.adjustments || state.loading || film.busy) return;
  if (isInverted(state)) {
    await setStock(null);
    return;
  }
  const { film_negative: settings } = state.adjustments;
  if (settings.white[1] > 0) {
    await setStock(settings.stock);
    return;
  }
  film.busy = true;
  const stock = await detectFilmNegative(state.photoPath).finally(() => (film.busy = false));
  if (manualEdit.getState().photoPath !== state.photoPath) return;
  await setStock(stock ?? (state.adjustments.convert_to_grayscale ? 'BlackAndWhite' : 'Color'));
}

/// Whether the develop starts from scene light: a camera file, or any scan the
/// inversion turned into a positive.
export const sceneLight = (state) => !state?.renderedSource || isInverted(state);

const withStock = (adjustments, stock) => ({
  ...adjustments,
  film_negative: { ...adjustments.film_negative, enabled: true, stock },
});

/// Picks what the open photo is: a negative of `stock`, or no negative (null).
/// The levels of the same stock come back as they were left, and the tool stays
/// on the photo.
export async function setStock(stock) {
  const { photoPath, adjustments } = manualEdit.getState();
  const settings = adjustments?.film_negative;
  if (!settings) return;
  film.asked = photoPath;
  if (!stock || (stock === settings.stock && settings.white[1] > 0)) {
    manualEdit.setAdjustmentsPath('film_negative.enabled', Boolean(stock), GLIDE);
    return;
  }
  await invert(stock);
}

/// Takes `base` as the clear film; the density that prints white stays where it is.
export function setBase(base) {
  const from = manualEdit.getState().adjustments?.film_negative;
  if (!base || !from) return;
  const white = from.white.map((density, c) => Math.max(density + Math.log10(base[c] / from.base[c]), LEAST_RANGE));
  manualEdit.setAdjustmentsPaths([['film_negative.base', base], ['film_negative.white', white]], 'film_negative.base', GLIDE);
}

/// Measures the open photo as a negative of `stock` and inverts it, one step.
/// Rejects when the frame holds no picture. Resolves to null when an edit came
/// in between.
export async function invert(stock) {
  film.busy = true;
  try {
    return await requestOnEdit(
      manualEdit,
      ({ photoPath, adjustments }) => filmNegativeAuto({ photoPath, adjustments: withStock(adjustments, stock) }),
      (settings) => manualEdit.setAdjustmentsPath('film_negative', settings, GLIDE),
    );
  } finally {
    film.busy = false;
  }
}

/// The photos marked in the filmstrip beside the open one.
export function rollFrames(openPath) {
  const marked = traySelectionAssets();
  return marked.length < 2 ? [] : marked.filter((asset) => !isFilmstripCopy(asset) && asset.path !== openPath);
}

/// [`invert`] on the open photo and `frames` as one film: one step on the open
/// photo, one paste on the frames that are on it.
export async function invertRoll(frames) {
  const { photoPath, adjustments } = manualEdit.getState();
  film.busy = true;
  try {
    const films = await requestOnEdit(
      manualEdit,
      (state) => filmNegativeRoll(state, frames.map(({ path }) => path)),
      (levels) => manualEdit.setAdjustmentsPath('film_negative', levels[photoPath], GLIDE),
    );
    if (!films) return;
    const photos = frames.filter(({ path }) => films[path]).map(({ asset_id: id, path }) => ({ id: String(id), path }));
    const report = await pasteSettingsBatch(photos, adjustments, ['negative'], films);
    const { applied, failed } = report;
    showToast(t('manualEdit.pasteSettings.recap', { applied: applied + 1, failed, skipped: frames.length - applied - failed }), 'info', applied ? {
      action: t('manualEdit.setMatch.undo'),
      onaction: () => undoBatchApply(report.batch_id).catch((error) => showToast(String(error), 'error')),
    } : {});
  } finally {
    film.busy = false;
  }
}

/// The transform that frames the picture inside the film border, or null when
/// the frame shows no border.
export async function frameTransform(state) {
  const frame = await filmNegativeFrame(state);
  const transform = state.adjustments?.transform;
  if (!frame || !transform?.crop) return null;
  const { left, top, right, bottom, angle } = frame;
  const framed = {
    ...transform,
    rotation: angle,
    upright_mode: 'Off',
    crop: { ...transform.crop, left, top, right, bottom, angle: 0, aspect_ratio: 'Freeform' },
  };
  return { ...framed, crop: await resolveCrop(framed, state) };
}

/// What Auto does on film before the rest, a step of its own so that the rest
/// reads the positive: a scan that is a negative is inverted and framed inside
/// its border, a photo already inverted is only framed. A crop stays as it is.
/// Resolves to null when an edit came in between.
export async function invertForAuto() {
  film.busy = true;
  try {
    return await requestOnEdit(
      manualEdit,
      async (snapshot) => {
        const { photoPath, adjustments } = snapshot;
        const writes = [];
        let settings = adjustments.film_negative;
        if (!isInverted(snapshot)) {
          const stock = await detectFilmNegative(photoPath);
          if (!stock) return writes;
          settings = await filmNegativeAuto({ photoPath, adjustments: withStock(adjustments, stock) });
          writes.push(['film_negative', settings]);
        }
        const inverted = { ...snapshot, adjustments: { ...adjustments, film_negative: settings } };
        const transform = adjustments.transform?.crop?.enabled ? null : await frameTransform(inverted);
        if (transform) writes.push(['transform', transform]);
        return writes;
      },
      // The inversion and its crop are one step, dropped from the history together or not at all.
      (writes) => manualEdit.setAdjustmentsPaths(writes, writes.length > 1 ? 'auto' : writes[0]?.[0], GLIDE),
    );
  } finally {
    film.busy = false;
  }
}
