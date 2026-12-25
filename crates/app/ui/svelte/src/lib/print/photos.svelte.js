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

// What the sheet shows of a photo: its picture, sharp for its size on screen,
// the pixels its develop has, and the words of its caption. Only the pages on
// screen ask for them; a file asks for all.

import { formatWallClockDay } from '../capture-wall-clock.js';
import { expandTokens } from '../export-filename.js';
import { loadIptc } from '../iptc.svelte.js';
import {
  getLanguage,
  importThumbnail,
  importThumbnailUrl,
  invoke,
  libraryAssetDetails,
  libraryPreviewLarge,
  libraryPreviewLargeUrl,
  libraryThumbnail,
  libraryThumbnailUrl,
  previewVariantId,
} from '../library-bridge.js';
import { photoName } from './desk.svelte.js';
import { CAPTIONS } from './sheet.js';

// Past this size on screen the grid's thumbnail is visibly enlarged.
const THUMBNAIL_PX = 420;

const sizes = new Map();
const words = new Map();
const cameras = new Map();

let revision = $state(0);
let frame = 0;
function changed() {
  frame ||= requestAnimationFrame(() => {
    frame = 0;
    revision += 1;
  });
}

window.addEventListener('redlnx:library-preview-updated', changed);

// The photos whose stored previews are brought up to their develop, one at a
// time and once since the workspace opened: who still shows each one, null once
// its turn has come.
const develops = new Map();
let checking = Promise.resolve();
// The develop of the photos the library has only the camera's picture of, or
// nothing at all: object URLs, for this sitting.
const pictures = new Map();

/// A new sitting: what was read of the photos may have changed since. `saved`
/// settles when the open photo's last edit is written.
export function startPhotos(saved) {
  for (const url of pictures.values()) URL.revokeObjectURL(url);
  for (const store of [develops, pictures, sizes, words]) store.clear();
  checking = Promise.resolve(saved).catch((error) => console.warn('[print] last edit not saved', error));
}

function wantDevelop({ key, asset }, isCurrent) {
  const asked = develops.get(key);
  if (asked === null) return;
  if (asked) {
    asked.push(isCurrent);
    return;
  }
  const shown = [isCurrent];
  develops.set(key, shown);
  checking = checking.then(async () => {
    // Laid anew by another sitting, or scrolled away: asked again when it shows.
    if (develops.get(key) !== shown) return;
    if (!shown.some((still) => still())) {
      develops.delete(key);
      return;
    }
    develops.set(key, null);
    try {
      const jpeg = await invoke('refresh_develop_preview', { photoPath: asset.path, variantId: previewVariantId(asset) });
      if (!jpeg.byteLength || develops.get(key) !== null) return;
      pictures.set(key, URL.createObjectURL(new Blob([jpeg], { type: 'image/jpeg' })));
      changed();
    } catch (error) {
      console.warn('[print] develop not shown', asset.path, error);
    }
  });
}

export function photoUrl({ key, asset }, px) {
  void revision;
  if (pictures.has(key)) return pictures.get(key);
  if (!asset.asset_id) return importThumbnailUrl(asset.path);
  const variant = previewVariantId(asset);
  return (px > THUMBNAIL_PX && libraryPreviewLargeUrl(asset.asset_id, variant)) || libraryThumbnailUrl(asset.asset_id, variant);
}

/// The thumbnail first, then the large preview where it shows, both again once
/// they are the photo's develop.
export async function wantPhoto({ key, asset }, px, isCurrent) {
  const variant = previewVariantId(asset);
  wantDevelop({ key, asset }, isCurrent);
  try {
    if (!asset.asset_id) {
      if (importThumbnailUrl(asset.path)) return;
      await importThumbnail(asset.path, 'visible', isCurrent);
      changed();
      return;
    }
    if (!libraryThumbnailUrl(asset.asset_id, variant)) {
      await libraryThumbnail(asset.asset_id, 'visible', isCurrent, variant);
      changed();
    }
    if (px > THUMBNAIL_PX && isCurrent() && !libraryPreviewLargeUrl(asset.asset_id, variant)) {
      await libraryPreviewLarge(asset.asset_id, 'visible', isCurrent, variant);
      changed();
    }
  } catch (_) {
    // The cell keeps the photo's place and its name.
  }
}

// Asks once for each photo of `items` that `store` does not hold; a failure
// is held too, as nothing to say.
async function fill(store, items, ask) {
  const missing = items.filter((item) => !store.has(item.key));
  if (!missing.length) return;
  for (const item of missing) store.set(item.key, null);
  try {
    const found = await ask(missing.map((item) => item.asset));
    missing.forEach((item, index) => store.set(item.key, found[index] ?? null));
  } catch (error) {
    console.warn('[print] facts unavailable', error);
  }
  changed();
}

/// Reads what the captions of `settings` say of `items`, and how many pixels
/// their develops have.
export const wantFacts = (items, { caption }) =>
  Promise.all([
    fill(sizes, items, (assets) =>
      invoke('print_photo_sizes', {
        photos: assets.map((asset) => ({ path: asset.path, variantId: previewVariantId(asset) })),
      }),
    ),
    (caption.title || caption.text || names(caption, 'title')) && fill(words, items, (assets) => loadIptc(assets.map((asset) => asset.path))),
    (caption.camera || names(caption, 'camera')) &&
      fill(cameras, items, (assets) =>
        Promise.all(assets.map((asset) => (asset.asset_id ? libraryAssetDetails(asset.asset_id).catch(() => null) : null))),
      ),
  ]);

/// The size of the developed photo in pixels, or null until it is known.
export function pixelsOf(item) {
  void revision;
  const size = sizes.get(item.key);
  return size ? { width: size[0], height: size[1] } : null;
}

export function aspectOf(item) {
  const size = pixelsOf(item);
  if (size) return size.width / size.height;
  const { width, height, orientation } = item.asset;
  if (!width || !height) return 1.5;
  return orientation >= 5 ? height / width : width / height;
}

const trimmed = (value, digits) => Number(value.toFixed(digits));

function exposure(details) {
  if (!details) return '';
  const { model, focal_length: focal, aperture, shutter_speed: speed, iso } = details;
  return [
    model,
    focal && `${trimmed(focal, 0)} mm`,
    aperture && `f/${trimmed(aperture, 1)}`,
    speed && (speed < 0.4 ? `1/${Math.round(1 / speed)} s` : `${trimmed(speed, 1)} s`),
    iso && `ISO ${iso}`,
  ]
    .filter(Boolean)
    .join(', ');
}

// The custom caption is on and says `token`.
const names = ({ custom, template }, token) => custom && template.includes(`{${token}}`);

/// The lines under a photo, as many as `settings` turns on.
export function captionOf({ key, asset }, index, { caption }) {
  void revision;
  const lines = {
    name: () => photoName(asset),
    date: () => (asset.capture_ts ? formatWallClockDay(asset.capture_ts, getLanguage()) : ''),
    title: () => words.get(key)?.title ?? '',
    text: () => words.get(key)?.caption ?? '',
    camera: () => exposure(cameras.get(key)),
    rating: () => '★'.repeat(asset.rating || 0),
    custom: () =>
      expandTokens(caption.template, {
        path: asset.path,
        index,
        captureTs: asset.capture_ts,
        camera: cameras.get(key)?.model ?? '',
        title: words.get(key)?.title ?? '',
        variant: previewVariantId(asset) ? (asset.variant_label ?? '') : '',
      }),
  };
  return CAPTIONS.filter((kind) => caption[kind]).map((kind) => lines[kind]());
}
