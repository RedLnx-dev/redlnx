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

//! Packs catalog feature: pure helpers (no DOM, no app `state`, no
//! module-level mutable state).

import { t } from '../../i18n/index.js';
import { COVER_IMAGE_EXTENSIONS } from './catalog.constants.js';
import { displayGenre } from './detail.helpers.js';

export { displayGenre };

export function displayStyleTag(value) {
  return displayGenre(value);
}

export function displayPackCreator(value) {
  return String(value || '').toLowerCase() === 'you' ? t('common.you') : String(value || '');
}

export function isCoverImagePath(path) {
  const ext = String(path || '').split('.').pop()?.toLowerCase();
  return Boolean(ext && COVER_IMAGE_EXTENSIONS.has(ext));
}

export function generateCoverGradient(adjustment, isBuiltin) {
  // Single-hue overlay: primary color at top, fading to transparent toward
  // the bottom. Saturation modulated by exposure/contrast so different packs
  // still feel distinct, but no more red→blue diagonal that read as AI cover.
  const exposure = adjustment.exposure || 0;
  const contrast = adjustment.contrast || 0;
  const baseMix = isBuiltin ? 36 : 28;
  const topMix = Math.round(Math.max(20, Math.min(70, baseMix + exposure * 5 + Math.abs(contrast) * 0.06)));
  return `background: linear-gradient(180deg, color-mix(in srgb, var(--primary) ${topMix}%, transparent) 0%, transparent 100%), var(--bg-elevated);`;
}

export function renderMiniToneBars(adjustment) {
  const bars = [
    { key: 'exposure', label: 'exp', max: 5 },
    { key: 'contrast', label: 'con', max: 100 },
    { key: 'highlights', label: 'hi', max: 100 },
    { key: 'shadows', label: 'sh', max: 100 }
  ];

  let html = '<div class="pack-mini-bars">';
  for (const bar of bars) {
    const value = adjustment[bar.key] || 0;
    const pct = Math.min(Math.abs(value) / bar.max * 50, 50);
    const cls = value >= 0 ? 'positive' : 'negative';
    html += `<div class="pack-mini-bar">
      <span class="pack-mini-bar-label">${bar.label}</span>
      <div class="pack-mini-bar-track">
        <div class="pack-mini-bar-fill ${cls}" style="width:${pct}%"></div>
      </div>
    </div>`;
  }
  return html + '</div>';
}
