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

const STORAGE_KEY = 'redlnx.ui.motion.enabled';

export function getUiMotionEnabled() {
  try {
    return localStorage.getItem(STORAGE_KEY) !== '0';
  } catch (_) {
    return true;
  }
}

export function applyUiMotion(enabled = getUiMotionEnabled()) {
  if (typeof document === 'undefined') return enabled;
  document.documentElement.dataset.motion = enabled ? 'on' : 'off';
  return enabled;
}

export function setUiMotionEnabled(enabled) {
  const next = Boolean(enabled);
  try {
    localStorage.setItem(STORAGE_KEY, next ? '1' : '0');
  } catch (_) {
    void 0;
  }
  applyUiMotion(next);
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new CustomEvent('redlnx:motion-changed', { detail: { enabled: next } }));
  }
  return next;
}

export function uiMotionEnabled() {
  return typeof document === 'undefined' || document.documentElement.dataset.motion !== 'off';
}

/// Raw value of a motion token (tokens.css) as the motion setting maps it,
/// e.g. a `cubic-bezier()` for WAAPI or Auto-Animate.
export function motionToken(name) {
  if (typeof document === 'undefined') return '';
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

/// Duration of a motion token (tokens.css) in ms, as the motion setting
/// currently maps it, so JS animations follow the same reduced state as CSS.
export function motionMs(name) {
  const value = motionToken(name);
  const ms = Number.parseFloat(value);
  if (!Number.isFinite(ms)) return 0;
  return value.endsWith('ms') ? ms : ms * 1000;
}

function cubicBezier(x1, y1, x2, y2) {
  const at = (a, b, t) => 3 * a * (1 - t) ** 2 * t + 3 * b * (1 - t) * t ** 2 + t ** 3;
  const slope = (a, b, t) => 3 * a * (1 - t) ** 2 + 6 * (b - a) * (1 - t) * t + 3 * (1 - b) * t ** 2;
  return (x) => {
    if (x <= 0 || x >= 1) return x;
    let t = x;
    for (let i = 0; i < 8; i += 1) {
      const d = slope(x1, x2, t);
      if (Math.abs(d) < 1e-6) break;
      t = Math.min(1, Math.max(0, t - (at(x1, x2, t) - x) / d));
    }
    return at(y1, y2, t);
  };
}

const easings = new Map();

/// Easing function of a `cubic-bezier()` motion token, for rAF/Svelte tweens.
export function motionEasing(name) {
  const value = motionToken(name);
  if (!easings.has(value)) {
    const points = value.match(/cubic-bezier\(([^)]+)\)/)?.[1].split(',').map(Number);
    const valid = points?.length === 4 && points.every(Number.isFinite);
    easings.set(value, valid ? cubicBezier(...points) : (t) => t);
  }
  return easings.get(value);
}

/// Tween options for a programmatic value glide (preset, auto, reset, undo
/// button); `instant` for the user's own drag and keyboard actions.
export function glideOptions(instant) {
  if (instant) return { duration: 0 };
  return { duration: motionMs('--dur-glide'), easing: motionEasing('--ease-glide') };
}

/// Tween options for the tone curve morph, which follows every change that is
/// not the curve's own drag.
export function morphOptions(instant) {
  if (instant) return { duration: 0 };
  return { duration: motionMs('--dur-curve'), easing: motionEasing('--ease-morph') };
}
