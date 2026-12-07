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

//! Post preview feature: pure helpers for tag inference, genre mapping and
//! camera brands (no DOM, no app `state`, no module-level mutable state).

import { basename, extension } from '../../shared/path.js';
import { uniqueTags } from '../../shared/utils.js';
import { t } from '../../i18n/index.js';
import { EXT_BRAND } from './preview.constants.js';

export function displaySceneTag(value) {
  const text = String(value || '').trim();
  if (!text) return '';
  if (text.startsWith('style:')) {
    return `${t('post.style')}: ${text.slice(6)}`;
  }
  const key = text
    .replace(/&/g, ' and ')
    .replace(/[^a-z0-9]+/gi, ' ')
    .trim()
    .replace(/\s+([a-z0-9])/gi, (_, char) => char.toUpperCase())
    .replace(/^([A-Z])/, (char) => char.toLowerCase());
  const translated = t(`sceneTags.${key}`);
  return translated === `sceneTags.${key}` ? text : translated;
}

export function inferPhotoTags(path, globalTags, styleKey) {
  const file = basename(path).toLowerCase();
  const tags = [];

  if (file.includes('portrait') || file.includes('people') || file.includes('model')) tags.push('person');
  if (file.includes('night') || file.includes('astro') || file.includes('live')) tags.push('low light');
  if (file.includes('land') || file.includes('mount') || file.includes('sun')) tags.push('outdoor');
  if (file.includes('wedding') || file.includes('event')) tags.push('event');

  if (!tags.length) {
    tags.push(...globalTags.slice(0, 2));
  }

  tags.push(`style:${styleKey}`);
  return uniqueTags(tags).slice(0, 3);
}

export function inferCameraBrands(files) {
  const brands = new Set();
  for (const file of files) {
    const ext = file.split('.').pop()?.toLowerCase() ?? '';
    const brand = EXT_BRAND[ext];
    if (brand) brands.add(brand);
  }
    return brands.size > 0 ? [...brands].join(', ') : t('common.unknown');
}
