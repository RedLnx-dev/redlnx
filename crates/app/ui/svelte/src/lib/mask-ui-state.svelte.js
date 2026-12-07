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

import { untrack } from 'svelte';
import { maskData, maskId, maskType } from './masks.js';

const STORAGE_ACTIVE = 'redlnx.manualEdit.masks.active';
const STORAGE_OVERLAY = 'redlnx.manualEdit.masks.overlay';
const STORAGE_BRUSH_SIZE = 'redlnx.manualEdit.masks.brush.size';
const STORAGE_BRUSH_FEATHER = 'redlnx.manualEdit.masks.brush.feather';
const STORAGE_BRUSH_FLOW = 'redlnx.manualEdit.masks.brush.flow';
const STORAGE_OVERLAY_COLOR = 'redlnx.manualEdit.masks.overlay.color';
const STORAGE_TOOLBAR = 'redlnx.manualEdit.masks.toolbar';

/// The overlay tints: a token each, so every theme keeps them legible.
export const OVERLAY_COLORS = ['primary', 'success', 'text-bright'];
/// How strongly a fully selected pixel is tinted: the photo stays readable.
export const OVERLAY_OPACITY = 0.5;

function stored(key, fallback) {
  try {
    return localStorage.getItem(key) ?? fallback;
  } catch (_) {
    return fallback;
  }
}

function storedNumber(key, fallback, minimum, maximum) {
  const value = Number(stored(key, fallback));
  return Number.isFinite(value) ? Math.max(minimum, Math.min(maximum, value)) : fallback;
}

export const maskUiState = $state({
  activeId: stored(STORAGE_ACTIVE, ''),
  overlay: stored(STORAGE_OVERLAY, '0') === '1',
  overlayHold: false,
  overlayColor: OVERLAY_COLORS.includes(stored(STORAGE_OVERLAY_COLOR, '')) ? stored(STORAGE_OVERLAY_COLOR, '') : OVERLAY_COLORS[0],
  // Where the photographer left the mask bar, from its home at the bottom.
  toolbarOffset: (() => { try { return JSON.parse(stored(STORAGE_TOOLBAR, '{"x":0,"y":0}')); } catch (_) { return { x: 0, y: 0 }; } })(),
  geometryCreateId: '',
  clickSelect: false,
  // The mask a click selection replaces; a new mask without one.
  clickTarget: '',
  // With a join, the clicked area enters the active mask that way instead.
  clickMode: '',
  // The mask whose edge refinement is open in the panel, from its menu.
  refineId: '',
  semanticPreview: null,
  // The viewer's Point Color range view: `{ maskId, sampleId, width, height,
  // weights, lightness }` in the displayed geometry, or null.
  pointColorRange: null,
  brushSize: storedNumber(STORAGE_BRUSH_SIZE, 8, 1, 50),
  brushFeather: storedNumber(STORAGE_BRUSH_FEATHER, 50, 0, 100),
  brushFlow: storedNumber(STORAGE_BRUSH_FLOW, 100, 1, 100),
  brushUndoDepth: {},
  brushUndoRequest: 0,
  brushUploadError: false,
  // Erasing from the bar, as holding Ctrl or Alt does while painting.
  brushErase: false,
  // What a model is drawing right now (a selection, face parts, an area, the
  // depth map): the photo says it is working while any is.
  working: [],
  // A region under the pointer, tinted on the photo before it is chosen:
  // `{ width, height, weights }` in the displayed geometry, or null.
  hoverPreview: null,
});

/// Every mask opens with its overlay in the last colour chosen; adjusting it
/// hides the overlay until the eye shows it again. A component joined to the
/// open mask (`reveal` false) keeps the overlay as it was.
export function selectMask(id, reveal = true) {
  if (reveal && id && id !== maskUiState.activeId) setMaskOverlay(true);
  maskUiState.activeId = id || '';
  try {
    localStorage.setItem(STORAGE_ACTIVE, maskUiState.activeId);
  } catch (_) {
    return;
  }
}

export function toggleMaskOverlay() {
  setMaskOverlay(!maskUiState.overlay);
}

export function setMaskOverlay(visible) {
  maskUiState.overlay = !!visible;
  try {
    localStorage.setItem(STORAGE_OVERLAY, maskUiState.overlay ? '1' : '0');
  } catch (_) {
    return;
  }
}

export function setOverlayColor(color) {
  if (!OVERLAY_COLORS.includes(color)) return;
  maskUiState.overlayColor = color;
  try {
    localStorage.setItem(STORAGE_OVERLAY_COLOR, maskUiState.overlayColor);
  } catch (_) {
    return;
  }
}

export function setToolbarOffset(offset) {
  maskUiState.toolbarOffset = { x: Math.round(offset.x), y: Math.round(offset.y) };
  try {
    localStorage.setItem(STORAGE_TOOLBAR, JSON.stringify(maskUiState.toolbarOffset));
  } catch (_) {
    return;
  }
}

// The stack panel owns adding and updating masks; the bar on the photo
// borrows those actions while the panel is mounted.
let actions = null;
export function registerMaskActions(next) {
  actions = next;
  return () => {
    if (actions === next) actions = null;
  };
}
export function maskActions() {
  return actions;
}

/// A slider touch under `node` hides the overlay; only its eye or shortcut
/// shows it again.
export function hideOverlayOnAdjust(node) {
  const touch = (event) => {
    if (event.target?.closest?.('.me-slider, input[type="range"]')) setMaskOverlay(false);
  };
  node.addEventListener('pointerdown', touch, true);
  node.addEventListener('keydown', touch, true);
  return {
    destroy() {
      node.removeEventListener('pointerdown', touch, true);
      node.removeEventListener('keydown', touch, true);
    },
  };
}

export function setOverlayHold(on) {
  maskUiState.overlayHold = !!on;
}

export function maskOverlayAltHold(node) {
  let alt = false;
  let hover = false;
  const apply = () => setOverlayHold(alt && hover);
  const key = (event) => {
    alt = event.altKey;
    apply();
  };
  const blur = () => {
    alt = false;
    apply();
  };
  const enter = () => {
    hover = true;
    apply();
  };
  const leave = () => {
    hover = false;
    apply();
  };
  window.addEventListener('keydown', key);
  window.addEventListener('keyup', key);
  window.addEventListener('blur', blur);
  node.addEventListener('pointerenter', enter);
  node.addEventListener('pointerleave', leave);
  return {
    destroy() {
      window.removeEventListener('keydown', key);
      window.removeEventListener('keyup', key);
      window.removeEventListener('blur', blur);
      node.removeEventListener('pointerenter', enter);
      node.removeEventListener('pointerleave', leave);
      setOverlayHold(false);
    },
  };
}

/// A row that runs past its strip scrolls sideways under the wheel; its
/// scrollbar stays hidden.
export function wheelScrollX(node) {
  const wheel = (event) => {
    if (node.scrollWidth <= node.clientWidth || !event.deltaY || event.deltaX) return;
    event.preventDefault();
    node.scrollLeft += event.deltaY;
  };
  node.addEventListener('wheel', wheel, { passive: false });
  return { destroy: () => node.removeEventListener('wheel', wheel) };
}

export function beginGeometryCreation(id) {
  maskUiState.geometryCreateId = id;
}

export function finishGeometryCreation() {
  maskUiState.geometryCreateId = '';
}

/// Arm (or disarm) the click-a-person tool. Nothing happens until the
/// photographer clicks: there is no selection without a gesture.
export function setClickSelect(armed, targetId = '', mode = '') {
  maskUiState.clickSelect = !!armed;
  maskUiState.clickTarget = armed ? targetId : '';
  maskUiState.clickMode = armed ? mode : '';
}

export function openMaskRefine(id) {
  maskUiState.refineId = id || '';
}

export function setBrushSetting(field, value) {
  const storage = {
    size: STORAGE_BRUSH_SIZE,
    feather: STORAGE_BRUSH_FEATHER,
    flow: STORAGE_BRUSH_FLOW,
  };
  maskUiState[`brush${field[0].toUpperCase()}${field.slice(1)}`] = value;
  try {
    localStorage.setItem(storage[field], String(value));
  } catch (_) {
    return;
  }
}

/// The brush's size, softness and flow as slider specs, for the mask bar and
/// the brush picker alike; `extra` adds per-field spec keys (the bar's hints).
export function brushSpecs(extra = {}) {
  const spec = (field, labelKey, min, max, defaultValue) => ({
    labelKey, min, max, defaultValue, suffix: '%', ...extra[field],
    // The size moves in tenths, as the shortcuts step it.
    step: field === 'size' ? 0.1 : 1, float: field === 'size',
    value: maskUiState[`brush${field[0].toUpperCase()}${field.slice(1)}`],
    commit: (value) => setBrushSetting(field, value),
  });
  return [
    spec('size', 'manualEdit.masks.brushSize', 1, 50, 8),
    spec('feather', 'manualEdit.masks.brushFeather', 0, 100, 50),
    spec('flow', 'manualEdit.masks.brushFlow', 1, 100, 100),
  ];
}

export function densitySpec(mask) {
  return {
    labelKey: 'manualEdit.masks.density', min: 0, max: 100, step: 1, defaultValue: 100,
    value: maskData(mask).density ?? 100, commit: (value) => maskActions()?.update(maskId(mask), 'density', value),
  };
}

/// Edge softness control: radial / depth band fade, else selection feather.
/// Null for brush and gradients, which have their own.
export function maskFeatherSpec(mask) {
  const type = maskType(mask);
  const data = maskData(mask);
  if (type === 'Radial' || type === 'DepthRange') {
    return {
      labelKey: 'manualEdit.masks.toolbar.feather',
      min: 0, max: 100, step: 1, defaultValue: type === 'Radial' ? 50 : 5, suffix: '%',
      value: Math.round((data.feather ?? (type === 'Radial' ? 0.5 : 0.05)) * 100),
      commit: (value) => maskActions()?.update(maskId(mask), 'feather', value / 100),
    };
  }
  if (!data.adjustments?.selection_refinement || ['Brush', 'Linear'].includes(type)) return null;
  return {
    labelKey: 'manualEdit.masks.toolbar.feather',
    min: 0, max: 5, step: 0.1, defaultValue: 0, float: true, suffix: '%',
    value: data.adjustments.selection_refinement.feather_pct ?? 0,
    commit: (value) => maskActions()?.update(maskId(mask), 'adjustments.selection_refinement.feather_pct', value),
  };
}

export function recordBrushStroke(maskId) {
  maskUiState.brushUndoDepth = {
    ...maskUiState.brushUndoDepth,
    [maskId]: (maskUiState.brushUndoDepth[maskId] ?? 0) + 1,
  };
}

export function consumeBrushUndo(maskId) {
  const depth = maskUiState.brushUndoDepth[maskId] ?? 0;
  if (depth <= 0) return false;
  maskUiState.brushUndoDepth = {
    ...maskUiState.brushUndoDepth,
    [maskId]: depth - 1,
  };
  return true;
}

export function requestBrushUndo() {
  maskUiState.brushUndoRequest += 1;
}

export function resetBrushSession() {
  maskUiState.brushUndoDepth = {};
  maskUiState.brushUploadError = false;
}

/// Called from effects: it reads the list untracked and writes only a change,
/// so the effect that reports its work does not depend on the list it writes.
export function setMaskWork(source, on) {
  untrack(() => {
    const working = maskUiState.working;
    if (working.includes(source) === !!on) return;
    maskUiState.working = on ? [...working, source] : working.filter((entry) => entry !== source);
  });
}

export function setHoverPreview(preview) {
  maskUiState.hoverPreview = preview;
}

export function setBrushErase(on) {
  maskUiState.brushErase = !!on;
}

export function setBrushUploadError(failed) {
  maskUiState.brushUploadError = failed;
}

export function setSemanticPreview(preview) {
  maskUiState.semanticPreview = preview;
}

export function setPointColorRange(range) {
  maskUiState.pointColorRange = range;
}
