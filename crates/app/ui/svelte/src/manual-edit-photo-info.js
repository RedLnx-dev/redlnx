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

import { basename } from '../../shared/path.js';

export function formatShutter(seconds, fallback = '—') {
  const value = Number(seconds);
  if (!Number.isFinite(value) || value <= 0) return fallback;
  if (value >= 1) return `${value % 1 === 0 ? value : value.toFixed(1)}s`;
  return `1/${Math.round(1 / value)}s`;
}

export function formatCaptureTime(input, fallback = '—') {
  const text = String(input || '').trim();
  if (!text) return fallback;
  return text.replace(/^(\d{4}):(\d{2}):(\d{2})/, '$1-$2-$3').replace('T', ' ');
}

export function formatCaptureStamp(input) {
  const text = String(input || '').trim();
  if (!text) return '';
  const match = text.match(
    /^(\d{4})[:-](\d{2})[:-](\d{2})(?:[ T](\d{2}):(\d{2}))?/,
  );
  if (!match) return text.replace('T', ' ');
  const [, year, month, day, hour, minute] = match;
  return `${day}/${month}/${year}${hour ? ` — ${hour}:${minute}` : ''}`;
}

export function manualEditPhotoInfo(state = {}, photoPath = state.photoPath) {
  const make = String(state.cameraMake || '').trim();
  const model = String(state.cameraModel || '').trim();
  const camera =
    make && model
      ? model.toLocaleLowerCase().startsWith(make.toLocaleLowerCase())
        ? model
        : `${make} ${model}`
      : make || model;
  return {
    filename: basename(photoPath),
    captured: state.captureMetadata?.capture_time || '',
    camera,
    lens: state.captureMetadata?.lens || state.lensProfileName || '',
  };
}

/// Active develop's saved render version vs the current engine render version.
/// Virtual copies carry their own render version on their variant record.
export function renderVersionInfo(state = {}) {
  const saved = state.activeVariantId
    ? (state.photoVariants?.find((variant) => variant.variantId === state.activeVariantId)
        ?.renderVersion ?? null)
    : (state.savedRenderVersion ?? null);
  const current = state.renderVersion ?? null;
  return {
    saved,
    current,
    older: saved != null && current != null && saved !== current,
  };
}
