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

import { basename, normalizePathKey } from './path.js';

export function indexThumbnail(map, path, dataUrl) {
  const normalized = normalizePathKey(path);
  const fileName = basename(path).toLowerCase();

  if (path) {
    map[path] = dataUrl;
  }
  if (normalized) {
    map[normalized] = dataUrl;
  }
  if (fileName) {
    map[`name:${fileName}`] = dataUrl;
  }
}

export function resolveThumbnail(map, path) {
  const normalized = normalizePathKey(path);
  const fileName = basename(path).toLowerCase();

  return map?.[path]
    || map?.[normalized]
    || map?.[`name:${fileName}`]
    || null;
}

export function thumbnailFallbackSrc(path, label = null) {
  const fileName = basename(path) || 'Photo';
  const ext = String(label || fileName.split('.').pop() || 'RAW').toUpperCase().slice(0, 5);
  const displayName = truncateMiddle(fileName, 24);
  const accent = readThemeColor('--primary', 'Highlight');
  const accentDark = readThemeColor('--bg-subtle', 'CanvasText');
  const bgStart = readThemeColor('--bg-elevated', 'Canvas');
  const bgEnd = readThemeColor('--bg-input', 'Canvas');
  const mediaFg = readThemeColor('--media-bg', 'CanvasText');
  const chipBg = readThemeColor('--overlay-chip-bg', 'CanvasText');
  const chipBorder = readThemeColor('--overlay-chip-border', 'CanvasText');
  const text = readThemeColor('--overlay-chip-text', 'Canvas');
  const svg = `
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 240" role="img" aria-label="${escapeXml(fileName)} thumbnail fallback">
      <defs>
        <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stop-color="${escapeXml(bgStart)}"/>
          <stop offset="0.56" stop-color="${escapeXml(accentDark)}"/>
          <stop offset="1" stop-color="${escapeXml(bgEnd)}"/>
        </linearGradient>
        <linearGradient id="shine" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stop-color="${escapeXml(text)}" stop-opacity="0.2"/>
          <stop offset="1" stop-color="${escapeXml(text)}" stop-opacity="0"/>
        </linearGradient>
      </defs>
      <rect width="320" height="240" fill="url(#bg)"/>
      <path d="M0 176L58 136L96 158L151 98L198 142L236 112L320 174V240H0Z" fill="${escapeXml(accent)}" opacity="0.34"/>
      <path d="M0 190L68 151L106 171L154 122L204 159L245 136L320 186V240H0Z" fill="${escapeXml(mediaFg)}" opacity="0.52"/>
      <circle cx="248" cy="58" r="26" fill="url(#shine)"/>
      <rect x="18" y="18" width="72" height="34" rx="17" fill="${escapeXml(chipBg)}" stroke="${escapeXml(chipBorder)}"/>
      <text x="54" y="40" text-anchor="middle" font-family="Instrument Sans, Arial, sans-serif" font-size="17" font-weight="800" fill="${escapeXml(text)}" letter-spacing="2">${escapeXml(ext)}</text>
      <rect x="18" y="188" width="284" height="34" rx="8" fill="${escapeXml(chipBg)}"/>
      <text x="30" y="210" font-family="Instrument Sans, Arial, sans-serif" font-size="16" font-weight="700" fill="${escapeXml(text)}">${escapeXml(displayName)}</text>
    </svg>
  `.trim();

  return `data:image/svg+xml;charset=UTF-8,${encodeURIComponent(svg)}`;
}

export function attachThumbnailFallbacks(container) {
  container?.querySelectorAll('img[data-fallback-src]').forEach((img) => {
    if (img.dataset.fallbackReady === '1') return;
    img.dataset.fallbackReady = '1';

    const applyFallback = () => {
      const fallback = img.dataset.fallbackSrc;
      if (!fallback || img.dataset.fallbackActive === '1') return;
      img.dataset.fallbackActive = '1';
      img.src = fallback;
      img.classList.add('thumbnail-fallback-image');
    };

    img.addEventListener('error', applyFallback, { once: true });
    if (img.complete && img.naturalWidth === 0) {
      applyFallback();
    }
  });
}

function readThemeColor(name, fallback) {
  if (typeof window === 'undefined' || !window.getComputedStyle) return fallback;
  const value = window.getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return value || fallback;
}

function truncateMiddle(value, maxLength) {
  const text = String(value || 'Photo');
  if (text.length <= maxLength) return text;
  const keep = Math.max(4, Math.floor((maxLength - 1) / 2));
  return `${text.slice(0, keep)}...${text.slice(-keep)}`;
}

function escapeXml(value) {
  return String(value || '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&apos;');
}
