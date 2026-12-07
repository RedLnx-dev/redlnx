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

// A/B samples of a style on a photo, from the viewer renderer.
import { invoke, fileSrc } from '../../core/tauri.js';
import { t } from '../../i18n/index.js';

const samples = new Map();

function identityOf(style) {
  const pack =
    style?.content_hash ||
    style?.contentHash ||
    style?.pack_hash ||
    style?.packHash ||
    style?.id ||
    'anonymous-style';
  return `${pack}\u0000${JSON.stringify(style?.adjustment_preview || {})}\u0000${JSON.stringify(style?.photographer_edit || null)}`;
}

export function renderStyleSample(rawPath, style, intensity = 100) {
  if (!rawPath || !style) return Promise.resolve(null);
  const packHash = identityOf(style);
  const key = `${rawPath}\u0000${packHash}\u0000${intensity}`;
  if (samples.has(key)) return samples.get(key);

  const request = invoke('preview_style_sample', {
    rawPath,
    styleId: style.id || null,
    packHash,
    adjustments: style.adjustment_preview || null,
    styleStrength: intensity,
  })
    .then((sample) =>
      sample?.pathRender ? { src: fileSrc(sample.pathRender), adjustments: sample.adjustments || null } : null,
    )
    .catch((error) => {
      samples.delete(key);
      throw error;
    });
  samples.set(key, request);
  while (samples.size > 96) samples.delete(samples.keys().next().value);
  return request;
}

const signed = (value, digits = 0) => {
  const number = Number(value || 0);
  const text = number.toFixed(digits);
  return number > 0 ? `+${text}` : text;
};

/// What a sample's develop sets on the photo, as the compare's side rows;
/// `balanced`: the set is balanced first, which a one-photo sample cannot show.
export function sampleInfo(adjustments, balanced = false) {
  if (!adjustments) return [];
  const profile = adjustments.camera_profile;
  const profileName = typeof profile === 'string' ? profile.replace(/([a-z])([A-Z])/g, '$1 $2') : profile?.Custom || '';
  return [
    { id: 'exposure', label: t('manualEdit.basic.exposure'), value: `${signed(adjustments.exposure, 2)} EV` },
    { id: 'contrast', label: t('manualEdit.basic.contrast'), value: signed(adjustments.contrast) },
    { id: 'highlights', label: t('manualEdit.basic.highlights'), value: signed(adjustments.highlights) },
    { id: 'shadows', label: t('manualEdit.basic.shadows'), value: signed(adjustments.shadows) },
    { id: 'whites', label: t('manualEdit.basic.whites'), value: signed(adjustments.whites) },
    { id: 'blacks', label: t('manualEdit.basic.blacks'), value: signed(adjustments.blacks) },
    { id: 'temperature', label: t('manualEdit.basic.temperature'), value: adjustments.temperature ? `${adjustments.temperature} K` : '—' },
    { id: 'tint', label: t('manualEdit.basic.tint'), value: signed(adjustments.tint) },
    profileName && { id: 'profile', label: t('manualEdit.calibration.cameraProfile'), value: profileName },
    balanced && { id: 'balance', label: t('post.exportStyleUniform'), value: t('post.batchCompareNotShown') },
  ].filter(Boolean);
}
