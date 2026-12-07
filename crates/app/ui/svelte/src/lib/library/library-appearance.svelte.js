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

// Library appearance the user owns: how big the sidebar type is, how much air
// sits between photos, and whether tiles are outlined.
//
// Local-only preferences, kept in localStorage.
//
// Sidebar width is not a setting: the draggable divider persists itself; this
// store only gives drag and layout one owner.
//
// Type scale and photo border are CSS custom properties on the root, so they
// repaint without relayout. The gap feeds the justified layout and goes
// through the scroll manager.

const SIDEBAR_WIDTH_KEY = 'redlnx.library.sidebar.width';
const PHOTO_GAP_KEY = 'redlnx.library.photoGap';
const SIDEBAR_SCALE_KEY = 'redlnx.library.sidebar.scale';
const PHOTO_BORDER_KEY = 'redlnx.library.photoBorderWidth';

export const PHOTO_GAP_RANGE = { min: 0, max: 24 };
export const PHOTO_GAP_DEFAULT = 8;
export const SIDEBAR_SCALE_RANGE = { min: 90, max: 160 };
export const SIDEBAR_SCALE_DEFAULT = 100;
export const PHOTO_BORDER_RANGE = { min: 0, max: 5 };

function readNumber(key) {
  try {
    const raw = localStorage.getItem(key);
    if (raw === null || raw.trim() === '') return null;
    const value = Number(raw);
    return Number.isFinite(value) && value >= 0 ? value : null;
  } catch {
    return null;
  }
}

function readRange(key, range, fallback) {
  const value = readNumber(key);
  return value === null ? fallback : clamp(value, range.min, range.max);
}

function store(key, value) {
  try {
    localStorage.setItem(key, String(value));
  } catch {
    // Preferences are a convenience: a blocked storage must not break the view.
  }
}

function clamp(value, min, max) {
  return Math.round(Math.max(min, Math.min(max, value)));
}

export const appearance = $state({
  sidebarWidth: readNumber(SIDEBAR_WIDTH_KEY) || null,
  sidebarMin: 0,
  sidebarMax: 0,
  photoGap: readRange(PHOTO_GAP_KEY, PHOTO_GAP_RANGE, PHOTO_GAP_DEFAULT),
  photoBorder: readRange(PHOTO_BORDER_KEY, PHOTO_BORDER_RANGE, 0),
  sidebarScale: readRange(SIDEBAR_SCALE_KEY, SIDEBAR_SCALE_RANGE, SIDEBAR_SCALE_DEFAULT),
});

export function setSidebarBounds(min, max) {
  appearance.sidebarMin = min;
  appearance.sidebarMax = max;
}

export function setSidebarWidth(width, { persist = true } = {}) {
  const value = appearance.sidebarMax
    ? clamp(width, appearance.sidebarMin, appearance.sidebarMax)
    : Math.round(width);
  appearance.sidebarWidth = value;
  if (persist) store(SIDEBAR_WIDTH_KEY, value);
  return value;
}

export function setPhotoGap(gap) {
  appearance.photoGap = clamp(gap, PHOTO_GAP_RANGE.min, PHOTO_GAP_RANGE.max);
  store(PHOTO_GAP_KEY, appearance.photoGap);
}

export function setPhotoBorder(width) {
  appearance.photoBorder = clamp(width, PHOTO_BORDER_RANGE.min, PHOTO_BORDER_RANGE.max);
  store(PHOTO_BORDER_KEY, appearance.photoBorder);
  applyPhotoBorder();
}

export function setSidebarScale(percent) {
  appearance.sidebarScale = clamp(percent, SIDEBAR_SCALE_RANGE.min, SIDEBAR_SCALE_RANGE.max);
  store(SIDEBAR_SCALE_KEY, appearance.sidebarScale);
  applySidebarScale();
}

export function applyPhotoBorder() {
  document.documentElement.style.setProperty(
    '--lib-photo-border',
    appearance.photoBorder > 0
      ? `${appearance.photoBorder}px solid var(--border-light)`
      : '0 solid transparent',
  );
}

export function applySidebarScale() {
  document.documentElement.style.setProperty(
    '--lib-sidebar-scale',
    String(appearance.sidebarScale / 100),
  );
}

applyPhotoBorder();
applySidebarScale();
