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

import { ICONS } from '../../icons.js';
import { t } from '../../i18n/index.js';

export function packStyleCountLabel(leadStyle, styleCount = 1) {
  if (leadStyle?.is_imported) {
    const looks = leadStyle.collection_variant_count || 0;
    // An imported preset carries develop settings, not a LUT.
    if (!looks) return styleCount === 1 ? t('styles.onePreset') : t('styles.presetCount', { count: styleCount });
    return `${looks} ${t('styles.lutLooks')}`;
  }
  const substyles = leadStyle?.pack_substyle_count || 0;
  const noun = substyles === 1 ? 'substyle' : t('packs.substyles');
  return leadStyle?.pack_has_signature ? `signature + ${substyles} ${noun}` : `${substyles} ${noun}`;
}

export function styleGenreKey(label) {
  const lower = (label || '').toLowerCase();
  if (lower.includes('concert')) return 'concert';
  if (lower.includes('wedding')) return 'wedding';
  if (lower.includes('portrait')) return 'portrait';
  if (lower.includes('landscape')) return 'landscape';
  if (lower.includes('street')) return 'street';
  if (lower.includes('event')) return 'event';
  if (lower.includes('sports')) return 'sports';
  if (lower.includes('macro')) return 'macro';
  if (lower.includes('food')) return 'food';
  if (lower.includes('nostalgic')) return 'nostalgic';
  return 'general';
}

export function styleToken(style) {
  const iconMap = {
    concert: () => ICONS.concert(),
    wedding: () => ICONS.wedding(),
    portrait: () => ICONS.portrait(),
    landscape: () => ICONS.landscape(),
    street: () => ICONS.street(),
    event: () => ICONS.event(),
    sports: () => ICONS.sports(),
    macro: () => ICONS.macro(),
    astrophotography: () => ICONS.astro(),
    food: () => ICONS.food(),
    general: () => ICONS.general()
  };

  const key = styleGenreKey(style.genre);
  return (iconMap[key] || iconMap.general)();
}

export function genreIconMarkup(genre) {
  const iconMap = {
    concert: () => ICONS.concert(24),
    wedding: () => ICONS.wedding(24),
    portrait: () => ICONS.portrait(24),
    landscape: () => ICONS.landscape(24),
    street: () => ICONS.street(24),
    event: () => ICONS.event(24),
    sports: () => ICONS.sports(24),
    macro: () => ICONS.macro(24),
    astrophotography: () => ICONS.astro(24),
    food: () => ICONS.food(24),
    general: () => ICONS.general(24)
  };

  const key = styleGenreKey(genre);
  return (iconMap[key] || iconMap.general)();
}

// The fingerprint axes, in reading order. `texture` sits beside `clarity`
// because they are the same family and because the variant editor nudges it:
// an axis a slider can move but the fingerprint cannot show is a control with
// no read-out. TONE_CODES is positional — the two arrays move together.
const TONE_SLIDERS = [
  { key: 'exposure',   label: 'exposure',   max: 5,   fmt: (value) => value.toFixed(2) },
  { key: 'contrast',   label: 'contrast',   max: 100, fmt: (value) => String(Math.round(value)) },
  { key: 'highlights', label: 'highlights', max: 100, fmt: (value) => String(Math.round(value)) },
  { key: 'shadows',    label: 'shadows',    max: 100, fmt: (value) => String(Math.round(value)) },
  { key: 'clarity',    label: 'clarity',    max: 100, fmt: (value) => String(Math.round(value)) },
  { key: 'texture',    label: 'texture',    max: 100, fmt: (value) => String(Math.round(value)) },
  { key: 'vibrance',   label: 'vibrance',   max: 100, fmt: (value) => String(Math.round(value)) },
  { key: 'saturation', label: 'saturation', max: 100, fmt: (value) => String(Math.round(value)) },
  { key: 'sharpness',  label: 'sharpness',  max: 150, fmt: (value) => String(Math.round(value)) }
];

const TONE_CODES = ['EXPO', 'CONT', 'HIGH', 'SHAD', 'CLAR', 'TEXT', 'VIBR', 'SATU', 'SHAR'];

// adjustment_preview to the tone-fingerprint bars, level 0..100 with 50 =
// neutral (same math as renderToneBars). Shared by the Svelte views.
export function computeToneBars(preview = {}) {
  return TONE_SLIDERS.map((slider, i) => {
    const raw = preview[slider.key] ?? 0;
    const magnitude = Math.min(Math.abs(raw) / slider.max, 1);
    return {
      key: slider.key,
      code: TONE_CODES[i],
      level: 50 + (raw >= 0 ? 1 : -1) * magnitude * 50,
      negative: raw < 0,
      value: `${raw > 0 ? '+' : ''}${slider.fmt(raw)}`,
    };
  });
}

export function renderToneBars(container, preview, opts = {}) {
  if (!container) return;
  const showHeading = opts.heading !== false;
  let html = showHeading ? '<h4>TONE FINGERPRINT</h4>' : '';
  for (const slider of TONE_SLIDERS) {
    const raw = preview[slider.key] ?? 0;
    const pct = Math.min(Math.abs(raw) / slider.max * 50, 50);
    const cls = raw >= 0 ? 'positive' : 'negative';
    const sign = raw > 0 ? '+' : '';
    html += `
      <div class="tone-bar-row">
        <span class="tone-bar-label">${slider.label}</span>
        <div class="tone-bar-track">
          <div class="tone-bar-center"></div>
          <div class="tone-bar-fill ${cls}" style="width:${pct}%"></div>
        </div>
        <span class="tone-bar-value">${sign}${slider.fmt(raw)}</span>
      </div>`;
  }
  container.innerHTML = html;
}
