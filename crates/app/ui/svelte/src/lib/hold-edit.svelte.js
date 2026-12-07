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

// State for the hold-to-edit gesture: which lever, where the pointer was at
// keydown, and the value to restore on cancel. It commits through the same
// store call the panels use, so panel and HUD cannot produce different numbers.
//
// It tracks the pointer because a keydown carries no coordinates. Every key
// binding goes through the shortcut registry.

import { manualEdit } from './store-bridge.js';
import { basicSpec } from './basic-specs.js';
import { LOG_STEPS, backendToLog, logToBackend } from './slider-mapping.js';
import { beginDevelopDrag, endDevelopDrag } from './develop-drag.js';
import { registerShortcutHandler } from './shortcut-bridge.js';
import { openPhotoPicker, photoPicker } from './photo-picker.svelte.js';

/// Fraction of the lever's range per pixel of travel. Baked, never a setting.
const TRAVEL_FRACTION_PER_PX = 1 / 420;
const FINE_MULTIPLIER = 0.25;
const HOLD_GESTURE = 'hold-edit';

export const holdEdit = $state({
  active: null,
  menu: null,
  pointer: { x: 0, y: 0 },
});

function trackPointer() {
  const onMove = (event) => {
    holdEdit.pointer = { x: event.clientX, y: event.clientY };
    if (holdEdit.menu) {
      holdEdit.menu.selected = radialSector(event.clientX - holdEdit.menu.x, event.clientY - holdEdit.menu.y);
      return;
    }
    if (holdEdit.active?.kind === 'lever') moveLever(event);
  };
  document.addEventListener('pointermove', onMove, { passive: true });
  return () => document.removeEventListener('pointermove', onMove);
}

function readPath(adjustments, path) {
  return path.split('.').reduce((value, key) => (value == null ? value : value[key]), adjustments);
}

/// False when no photo is open: the registry then leaves the key alone.
export function beginHold(spec) {
  const state = manualEdit.getState();
  const { adjustments } = state;
  if (!adjustments || state.loading) return false;
  if (holdEdit.active) endHold();
  holdEdit.menu = null;
  const path = spec.field ?? spec.path;
  const initial = readPath(adjustments, path);
  const missing = initial == null || !Number.isFinite(Number(initial));
  const asShot = spec.asShotField && (missing || (spec.asShotSentinelField
    ? Number(initial) === 0 && Number(adjustments[spec.asShotSentinelField]) <= 0
    : Number(initial) <= 0));
  const measured = Number(state[spec.asShotField]);
  const from = asShot
    ? (Number.isFinite(measured) && (measured > 0 || spec.asShotAllowZero) ? measured : spec.defaultValue)
    : Number(initial ?? spec.defaultValue ?? 0);
  const seed = spec.asShotSeed?.(state, spec.field) ?? {};
  holdEdit.active = {
    kind: spec.kind ?? 'lever',
    spec,
    value: from,
    raw: spec.mapping === 'log' ? backendToLog(from, spec.min, spec.max) : from,
    path,
    photoPath: state.photoPath,
    variantId: state.activeVariantId,
    restore: [[path, initial], ...Object.keys(seed).map((field) => [field, adjustments[field]])],
    origin: { ...holdEdit.pointer },
    at: { ...holdEdit.pointer },
  };
  manualEdit.beginAdjustmentHistoryGesture(path);
  beginDevelopDrag(HOLD_GESTURE, path);
  return true;
}

export function endHold() {
  if (!holdEdit.active) return;
  manualEdit.endAdjustmentHistoryGesture(holdEdit.active.path);
  holdEdit.active = null;
  endDevelopDrag(HOLD_GESTURE);
}

/// Restore the values captured by the current history gesture.
export function cancelHold() {
  if (holdEdit.menu) { holdEdit.menu = null; return true; }
  const active = holdEdit.active;
  if (!active) return false;
  if (samePhoto(active)) manualEdit.setAdjustmentsPaths(active.restore, active.path);
  endHold();
  return true;
}

function commit(spec, value) {
  const seed = spec.asShotSeed?.(manualEdit.getState(), spec.field) ?? {};
  const path = spec.field ?? spec.path;
  manualEdit.setAdjustmentsPaths([...Object.entries(seed), [path, value]], path);
}

function samePhoto(active) {
  const state = manualEdit.getState();
  return !state.loading && state.photoPath === active.photoPath && state.activeVariantId === active.variantId;
}

function moveLever(event) {
  const active = holdEdit.active;
  if (!active) return;
  if (!samePhoto(active)) { endHold(); return; }
  const { spec } = active;
  const isLog = spec.mapping === 'log';
  const min = isLog ? 0 : Number(spec.min);
  const max = isLog ? LOG_STEPS : Number(spec.max);
  const span = max - min;
  const scale = event.shiftKey ? FINE_MULTIPLIER : 1;
  const delta = (event.clientX - active.at.x) * TRAVEL_FRACTION_PER_PX * span * scale;
  active.at = { ...holdEdit.pointer };
  if (delta === 0) return;
  const step = Number(spec.step) || 1;
  const raw = Math.min(max, Math.max(min, active.raw + delta));
  active.raw = raw;
  const value = isLog ? logToBackend(raw, spec.min, spec.max)
    : spec.float ? Math.round(raw / step) * step : Math.round(raw);
  if (value === active.value) return;
  active.value = value;
  commit(spec, value);
}

const HOLD_LEVERS = [
  ['develop.holdExposure', 'exposure'],
  ['develop.holdContrast', 'contrast'],
  ['develop.holdTint', 'tint'],
  ['develop.holdHighlights', 'highlights'],
  ['develop.holdShadows', 'shadows'],
  ['develop.holdWhites', 'whites'],
  ['develop.holdBlacks', 'blacks'],
  ['develop.holdSaturation', 'saturation'],
  ['develop.holdVibrance', 'vibrance'],
];

export const RADIAL_FIELDS = ['exposure', 'contrast', 'highlights', 'shadows', 'whites', 'blacks', 'saturation', 'vibrance', 'temperature', 'tint'];
export const RADIAL_STEP = 2 * Math.PI / RADIAL_FIELDS.length;

export function radialSector(x, y) {
  if (Math.hypot(x, y) < 26) return -1;
  return (Math.round((Math.atan2(y, x) + Math.PI / 2) / RADIAL_STEP) + RADIAL_FIELDS.length) % RADIAL_FIELDS.length;
}

export function chooseRadial(index) {
  const field = RADIAL_FIELDS[index];
  if (field) beginHold({ ...basicSpec(field), source: 'radial' });
}

export function radialTarget(node) {
  function onDown(event) {
    if (event.button !== 2 || (event.buttons & 1)) return;
    const state = manualEdit.getState();
    if (!state.adjustments || state.loading || state.showBaseline) return;
    const image = node.querySelector('.manual-edit-preview-image');
    if (!image?.naturalWidth) return;
    const rect = image.getBoundingClientRect();
    const scale = Math.min(rect.width / image.naturalWidth, rect.height / image.naturalHeight);
    const width = image.naturalWidth * scale;
    const height = image.naturalHeight * scale;
    if (Math.abs(event.clientX - rect.left - rect.width / 2) > width / 2
      || Math.abs(event.clientY - rect.top - rect.height / 2) > height / 2) return;
    event.preventDefault();
    event.stopPropagation();
    endHold();
    if (openPhotoPicker(event)) {
      holdEdit.menu = null;
      return;
    }
    const margin = 128;
    holdEdit.menu = {
      x: Math.max(margin, Math.min(window.innerWidth - margin, event.clientX)),
      y: Math.max(margin, Math.min(window.innerHeight - margin, event.clientY)),
      selected: -1,
      pointerId: event.pointerId,
      photoPath: state.photoPath,
      variantId: state.activeVariantId,
    };
  }
  function onContext(event) {
    if (!holdEdit.menu && holdEdit.active?.spec.source !== 'radial' && !photoPicker.at) return;
    event.preventDefault();
    event.stopImmediatePropagation();
  }
  node.addEventListener('pointerdown', onDown, true);
  node.addEventListener('contextmenu', onContext, true);
  return { destroy() {
    node.removeEventListener('pointerdown', onDown, true);
    node.removeEventListener('contextmenu', onContext, true);
    holdEdit.menu = null;
  } };
}

export function installHoldBindings() {
  const untrackPointer = trackPointer();
  const off = HOLD_LEVERS.map(([action, field]) =>
    registerShortcutHandler(action, {
      enabled: () => Boolean(manualEdit.getState().adjustments),
      press: () => {
        const spec = basicSpec(field);
        if (!spec) return false;
        return beginHold({ ...spec, kind: 'lever' });
      },
      release: () => { if (holdEdit.active?.path === field) endHold(); },
    }),
  );
  // Escape rides the registry's dismiss action, live only during a gesture.
  off.push(
    registerShortcutHandler('global.dismiss', {
      when: () => Boolean(holdEdit.active || holdEdit.menu),
      run: () => cancelHold(),
    }),
  );
  const close = () => { holdEdit.menu = null; endHold(); };
  let swallowClick = false;
  const onUp = (event) => {
    const menu = holdEdit.menu;
    if (!menu || event.pointerId !== menu.pointerId || event.button !== 2) return;
    chooseRadial(menu.selected);
  };
  const onDown = (event) => {
    if (event.button !== 0) return;
    if (holdEdit.menu && !event.target?.closest?.('.adjustment-radial')) {
      holdEdit.menu = null;
    } else if (holdEdit.active?.spec.source === 'radial') {
      endHold();
    } else return;
    swallowClick = true;
    event.preventDefault();
    event.stopImmediatePropagation();
  };
  const onClick = (event) => {
    if (!swallowClick) return;
    swallowClick = false;
    event.preventDefault();
    event.stopImmediatePropagation();
  };
  window.addEventListener('blur', close);
  document.addEventListener('pointercancel', close);
  document.addEventListener('pointerup', onUp);
  document.addEventListener('pointerdown', onDown, true);
  document.addEventListener('click', onClick, true);
  const unsubscribe = manualEdit.subscribe(() => {
    if (holdEdit.active && !samePhoto(holdEdit.active)) endHold();
    if (holdEdit.menu && !samePhoto(holdEdit.menu)) holdEdit.menu = null;
  });
  return () => {
    close();
    untrackPointer();
    unsubscribe();
    window.removeEventListener('blur', close);
    document.removeEventListener('pointercancel', close);
    document.removeEventListener('pointerup', onUp);
    document.removeEventListener('pointerdown', onDown, true);
    document.removeEventListener('click', onClick, true);
    off.forEach((unregister) => unregister());
  };
}
