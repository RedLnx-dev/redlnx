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

//! Settings > Appearance: the personal theme, the top-bar logo and the fonts.
//!
//! Kept in localStorage and applied as inline custom properties on <html>. The
//! module holds no state of its own because the vanilla shell and the Svelte
//! bundle each load a copy; APPEARANCE_EVENT tells both when something changed.
//! The personal theme sets only the public inputs of the theme contract
//! (tokens.css head); the [data-theme="custom"] derivation builds the rest.

import { fileSrc } from '../core/tauri.js';

const STORAGE_KEY = 'redlnx.appearance';
export const APPEARANCE_EVENT = 'redlnx:appearance-changed';
export const THEME_INPUTS = ['--bg', '--bg-elevated', '--border', '--text', '--text-muted', '--primary', '--success', '--warning', '--error'];
export const RADII = ['0px', '2px', '4px', '6px', '8px'];
export const FONT_SOURCES = ['default', 'system', 'file'];

// Carbon's inputs: the personal theme starts from the default look.
const DEFAULT_THEME = {
  dark: {
    '--bg': '#0d0d0f', '--bg-elevated': '#161619', '--border': '#26262a', '--text': '#d1d1d6', '--text-muted': '#808085',
    '--primary': '#e63946', '--success': '#5bb8c9', '--warning': '#cdb57a', '--error': '#e6716b', radius: '4px',
  },
  light: {
    '--bg': '#eeeef0', '--bg-elevated': '#fafafb', '--border': '#d2d2d8', '--text': '#232327', '--text-muted': '#62626b',
    '--primary': '#c42634', '--success': '#3898aa', '--warning': '#a4863d', '--error': '#c2362f', radius: '4px',
  },
};
const COMPUTED = ['--primary-contrast', '--success-contrast', '--warning-contrast', '--danger-contrast',
  '--accent-blue', '--accent-purple', '--accent-orange', '--accent-teal', '--radius', 'color-scheme'];
const ACCENT_HUES = { '--accent-blue': 203, '--accent-purple': 272, '--accent-orange': 38, '--accent-teal': 164 };
const FONT_FAMILY = { ui: 'RedLnx User UI', mono: 'RedLnx User Mono' };
const HEX = /^#[0-9a-f]{6}$/;
const loadedFonts = new Map();

function defaultFont() {
  return { source: 'default', family: '', path: '', name: '' };
}

function normalizeScheme(raw, fallback) {
  const out = { ...fallback };
  for (const key of THEME_INPUTS) {
    const value = String(raw?.[key] ?? '').trim().toLowerCase();
    if (HEX.test(value)) out[key] = value;
  }
  if (RADII.includes(raw?.radius)) out.radius = raw.radius;
  return out;
}

function normalizeFont(raw) {
  const font = defaultFont();
  if (!FONT_SOURCES.includes(raw?.source)) return font;
  font.source = raw.source;
  font.family = String(raw.family || '').replace(/["\\;{}]/g, '').trim().slice(0, 80);
  font.path = typeof raw.path === 'string' ? raw.path : '';
  font.name = typeof raw.name === 'string' ? raw.name : '';
  return font;
}

function normalize(raw) {
  return {
    theme: {
      dark: normalizeScheme(raw?.theme?.dark, DEFAULT_THEME.dark),
      light: normalizeScheme(raw?.theme?.light, DEFAULT_THEME.light),
    },
    logo: raw?.logo && typeof raw.logo.path === 'string' && raw.logo.path
      ? { path: raw.logo.path, name: String(raw.logo.name || ''), rev: Number(raw.logo.rev) || 0 }
      : null,
    fonts: { ui: normalizeFont(raw?.fonts?.ui), mono: normalizeFont(raw?.fonts?.mono) },
  };
}

export function readAppearance() {
  try {
    return normalize(JSON.parse(localStorage.getItem(STORAGE_KEY) || 'null'));
  } catch {
    return normalize(null);
  }
}

export function saveAppearance(next) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(normalize(next)));
  } catch (error) {
    console.warn('Unable to persist appearance:', error);
  }
  applyAppearance();
}

export function logoSrc(logo) {
  return logo ? `${fileSrc(logo.path)}?v=${logo.rev}` : null;
}

// ── colour maths for the values a theme computes once ─────────────────────
function rgb(hex) {
  return [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
}
function luminance(hex) {
  const [r, g, b] = rgb(hex).map((v) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a, b) {
  const x = luminance(a) + 0.05;
  const y = luminance(b) + 0.05;
  return Math.max(x, y) / Math.min(x, y);
}
function toHex(channels) {
  return `#${channels.map((v) => Math.round(Math.min(255, Math.max(0, v))).toString(16).padStart(2, '0')).join('')}`;
}
function mix(a, b, t) {
  const ca = rgb(a);
  const cb = rgb(b);
  return toHex(ca.map((v, i) => v * (1 - t) + cb[i] * t));
}
function hsl(h, s, l) {
  const k = (n) => (n + h / 30) % 12;
  const a = s * Math.min(l, 1 - l);
  const f = (n) => l - a * Math.max(-1, Math.min(k(n) - 3, 9 - k(n), 1));
  return toHex([f(0) * 255, f(8) * 255, f(4) * 255]);
}
// The accent hue at the lightness that reads at 3.2:1 on the panel.
function accent(hue, panel, dark) {
  let l = dark ? 0.62 : 0.4;
  let colour = hsl(hue, 0.62, l);
  for (let i = 0; i < 100 && contrast(colour, panel) < 3.2; i += 1) {
    l = Math.min(1, Math.max(0, l + (dark ? 0.01 : -0.01)));
    colour = hsl(hue, 0.62, l);
  }
  return colour;
}

export function computedTokens(values, scheme) {
  const dark = scheme === 'dark';
  const alt = dark ? mix(values['--bg'], '#000000', 0.4) : values['--text'];
  const on = (colour) => (contrast('#ffffff', colour) >= contrast(alt, colour) ? '#ffffff' : alt);
  const out = {
    'color-scheme': scheme,
    '--radius': values.radius,
    '--primary-contrast': on(values['--primary']),
    '--success-contrast': on(values['--success']),
    '--warning-contrast': on(values['--warning']),
    '--danger-contrast': on(values['--error']),
  };
  for (const [token, hue] of Object.entries(ACCENT_HUES)) out[token] = accent(hue, values['--bg-elevated'], dark);
  return out;
}

export function contrastOf(values) {
  return contrast(values['--text'], values['--bg-elevated']);
}

// ── fonts ─────────────────────────────────────────────────────────────────
function fontFile(role, path) {
  const key = `${role}:${path}`;
  if (!loadedFonts.has(key)) {
    const face = new FontFace(FONT_FAMILY[role], `url("${fileSrc(path)}")`);
    loadedFonts.set(key, face.load().then((loaded) => {
      document.fonts.add(loaded);
      return true;
    }).catch((error) => {
      console.warn('Unable to load the imported font:', error);
      return false;
    }));
  }
  return loadedFonts.get(key);
}

function applyFont(root, role, font) {
  const token = role === 'ui' ? '--font-ui' : '--font-mono';
  const stack = role === 'ui' ? 'var(--font-ui-stack)' : 'var(--font-mono-stack)';
  root.style.removeProperty(token);
  if (font.source === 'system' && font.family) {
    root.style.setProperty(token, `"${font.family}", ${stack}`);
  } else if (font.source === 'file' && font.path) {
    fontFile(role, font.path);
    root.style.setProperty(token, `"${FONT_FAMILY[role]}", ${stack}`);
  }
}

export function applyAppearance() {
  const root = document.documentElement;
  const appearance = readAppearance();
  for (const token of [...THEME_INPUTS, ...COMPUTED]) root.style.removeProperty(token);
  if (root.dataset.theme === 'custom') {
    const scheme = root.dataset.scheme === 'light' ? 'light' : 'dark';
    const values = appearance.theme[scheme];
    for (const token of THEME_INPUTS) root.style.setProperty(token, values[token]);
    for (const [token, value] of Object.entries(computedTokens(values, scheme))) root.style.setProperty(token, value);
  }
  applyFont(root, 'ui', appearance.fonts.ui);
  applyFont(root, 'mono', appearance.fonts.mono);
  window.dispatchEvent(new CustomEvent(APPEARANCE_EVENT));
}

// ── personal theme file ───────────────────────────────────────────────────
export function themeFile(appearance) {
  const strip = (values) => Object.fromEntries(Object.entries(values).map(([k, v]) => [k.replace(/^--/, ''), v]));
  const family = (font) => (font.source === 'system' ? font.family : null);
  return JSON.stringify({
    format: 'redlnx-theme',
    version: 1,
    dark: strip(appearance.theme.dark),
    light: strip(appearance.theme.light),
    fonts: { ui: family(appearance.fonts.ui), mono: family(appearance.fonts.mono) },
  }, null, 2);
}

// Returns the appearance with the file's theme, or null when it is not one.
export function withThemeFile(appearance, text) {
  let data;
  try {
    data = JSON.parse(text);
  } catch {
    return null;
  }
  if (data?.format !== 'redlnx-theme' || !data.dark || !data.light) return null;
  const tokens = (values) => Object.fromEntries(Object.entries(values).map(([k, v]) => [k === 'radius' ? k : `--${k}`, v]));
  const font = (current, familyName) => (typeof familyName === 'string' && familyName.trim()
    ? { ...defaultFont(), source: 'system', family: familyName }
    : current);
  return normalize({
    ...appearance,
    theme: { dark: tokens(data.dark), light: tokens(data.light) },
    fonts: { ui: font(appearance.fonts.ui, data.fonts?.ui), mono: font(appearance.fonts.mono, data.fonts?.mono) },
  });
}
