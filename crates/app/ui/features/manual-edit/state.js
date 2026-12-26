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

// Store of the open photo's develop adjustments (subscribe / dispatch /
// getState).

import { releaseObjectUrl, retainObjectUrl } from './preview-object-urls.js';

/// No photo open. The adjustments shape comes from `open_render_session`, never
/// from JS, so it cannot drift from the Rust struct.
const EMPTY_STATE = Object.freeze({
  photoPath: null,
  width: 0,
  height: 0,
  cameraMake: null,
  cameraModel: null,
  renderedSource: false,
  sensorMosaic: true,
  unsupportedIncrementalWb: false,
  captureMetadata: null,
  /// The film simulation the RAF was shot in, read from the file at open.
  /// Read-only provenance; `adjustments.film_simulation` stays the edit state.
  shotFilmSimulation: null,
  xmpLoaded: false,
  xmpLoadError: null,
  /// The render version the open develop was saved under (null when unknown)
  /// and the current one; the chrome marks the photo when they differ.
  savedRenderVersion: null,
  renderVersion: null,
  /// Develop adjustments JSON (snake_case), opaque: views go through the
  /// path helpers below.
  adjustments: null,
  photoVariants: [],
  activeVariantId: null,
  /// The adjustments last adopted or saved: the reference for unsaved-change
  /// checks. Autosave moves it, so it is not the before/after reference.
  baselineAdjustments: null,
  /// The photo with no edit at all, as the backend builds it at open: the
  /// before/after view's default reference.
  baseAdjustments: null,
  /// What the before/after view renders: the photo base, or a history step
  /// chosen with `setBeforeFromHistory`. Neither edits nor saves move it.
  beforeAdjustments: null,
  beforeVersionId: null,
  /// Before/after view on: the preview shows `beforeAdjustments` composed by
  /// `compareMode`. Session only, never in the XMP.
  showBaseline: false,
  /// 'full' shows the baseline alone; 'split' / 'split-tb' put it left of /
  /// above `splitPosition` (a fraction of the viewer width / height) with the
  /// edit after it; 'side' / 'side-tb' lay it in a pane of its own beside /
  /// above the edit, at the same zoom and pan.
  compareMode: 'full',
  splitPosition: 0.5,
  /// The catalog photo of the reference view (`{ assetId, path }`), kept
  /// while the developed photo changes, and whether that view is on.
  referencePhoto: null,
  showReference: false,
  /// The photo developed just before this one: what the reference view
  /// shows until a reference is chosen.
  referenceCandidate: null,
  /// A locked reference stays while the developed photo changes; an unlocked
  /// one follows `referenceCandidate`.
  referenceLocked: true,
  /// Crop tool active: the preview renders the uncropped frame so the overlay
  /// box sits on the full picture. Session only, never in the XMP.
  cropTool: false,
  /// The canvas it draws on, `[left, top, right, bottom]` in fractions of the
  /// frame: past it by the room the viewer leaves around; null = the frame.
  cropWindow: null,
  /// True between `open_render_session` start and metadata return.
  loading: false,
  openingPhotoPath: null,
  /// Embedded camera JPEG until the first rendered frame replaces it. Owns one
  /// reference to the object URL; the crossfade ghost holds its own.
  openingPreviewUrl: null,
  openingPreviewPath: null,
  /// Last error from a backend call, shown to the user via toast.
  error: null,
  /// `StyleLookInfo` from `load_style_look`, or null. Mirror only: the backend
  /// holds the cubes.
  styleLook: null,
  /// Bumped on look load / clear: the look is outside `adjustments`, so this is
  /// what re-keys the preview.
  lookVersion: 0,
  /// Backend scene label; null / '' = not classified.
  detectedScene: null,
  /// Mirror of `active_colour_tables` for the frame on screen, in apply order.
  /// Empty = only the sliders colour this photo.
  colourTables: [],
  /// Opt-in display colour management (off = assume sRGB). Session control,
  /// part of the render key.
  displayCm: false,
  /// Legacy imported-style cube outside the pack registry. Film simulations
  /// live in adjustments.look_pack; this mirror re-keys imported-style renders.
  activeLookPack: null,
  lrSeamV1: false,
  /// Monotonic, bumped by `notify` on any `RENDER_FIELDS` change. Orders render
  /// requests; not the edit's identity (undo restores older content).
  renderRevision: 0,
  saveState: 'saved',
  undoDepth: 0,
  redoDepth: 0,
  /// Adjustment key per step, oldest first: step `i` leads into timeline state
  /// `i + 1`. The timeline (`[...undoStack, adjustments, ...redoStack]`) has one
  /// more state than steps; state 0 is the photo as opened.
  historySteps: [],
  /// `{ value, previous }` of the step's field; empty for the wholesale-replace
  /// key, which names no field.
  historyValues: [],
  /// Where the timeline cursor sits: index of `adjustments` among the states.
  historyIndex: 0
});

let currentState = { ...EMPTY_STATE };
const listeners = new Set();
const HISTORY_LIMIT = 100;
const HISTORY_COALESCE_MS = 800;
let undoStack = [];
let redoStack = [];

/// Content identity of an immutable value, cached per object reference so an
/// undo does not re-serialize. Valid only because every setter replaces the
/// object it touches: an in-place mutation would leave a stale identity.
const identityCache = new WeakMap();

export function contentIdentity(value) {
  if (value === null || value === undefined) return null;
  if (typeof value !== 'object') return value;
  let identity = identityCache.get(value);
  if (identity === undefined) {
    try {
      identity = JSON.stringify(value);
    } catch (_) {
      identity = null;
    }
    identityCache.set(value, identity);
  }
  return identity;
}
// Invariant: `historySteps.length === undoStack.length + redoStack.length`;
// a drift mislabels every later entry.
let historySteps = [];
let lastHistoryChange = null;
let activeHistoryGesture = null;
const variantHistories = new Map();

function clearHistory() {
  undoStack = [];
  redoStack = [];
  historySteps = [];
  lastHistoryChange = null;
  activeHistoryGesture = null;
}

/// The value `key` names inside one timeline state; `undefined` for the
/// wholesale-replace key, which has no single field to read.
function stepValue(state, key) {
  if (!state || !key || key === 'adjustments') return undefined;
  return key.split('.').reduce((node, part) => (node == null ? undefined : node[part]), state);
}

/// Chronological states. The redo stack's top (array end) is its oldest state,
/// hence the reverse.
function timelineStates(adjustments) {
  return [...undoStack, adjustments, ...redoStack.slice().reverse()];
}

function historyState(adjustments = currentState.adjustments) {
  const states = timelineStates(adjustments);
  return {
    undoDepth: undoStack.length,
    redoDepth: redoStack.length,
    historySteps: historySteps.slice(),
    historyValues: historySteps.map((key, index) => ({
      value: stepValue(states[index + 1], key),
      previous: stepValue(states[index], key)
    })),
    historyIndex: undoStack.length,
    historyBeforeIndex: states.indexOf(currentState.beforeAdjustments)
  };
}

function recordAdjustmentHistory(key, coalesce = true) {
  if (!currentState.adjustments) return;
  const now = Date.now();
  const sameGesture = coalesce && lastHistoryChange?.key === key && now - lastHistoryChange.at < HISTORY_COALESCE_MS;
  if (!sameGesture) {
    undoStack.push(currentState.adjustments);
    // Editing after an undo drops the redone future — labels included.
    historySteps.length = undoStack.length - 1;
    historySteps.push(key);
    if (undoStack.length > HISTORY_LIMIT) {
      undoStack.shift();
      historySteps.shift();
    }
  }
  redoStack = [];
  lastHistoryChange = { key, at: now };
}

export function beginAdjustmentHistoryGesture(key) {
  activeHistoryGesture = { key, recorded: false };
}

export function endAdjustmentHistoryGesture(key) {
  if (activeHistoryGesture?.key !== key) return;
  activeHistoryGesture = null;
  lastHistoryChange = null;
}

/// Does an open gesture own `key`? Its own key, or anything nested under it:
/// a colour wheel declares `shadows_tint` and drives `shadows_tint.hue` and
/// `shadows_tint.saturation` from one drag.
function gestureOwns(key) {
  const open = activeHistoryGesture?.key;
  return open != null && (open === key || key.startsWith(`${open}.`));
}

/// Inside a gesture only the first change records, under the gesture's key:
/// one undo step per drag. Outside, `recordAdjustmentHistory` coalesces only
/// repeats of the same key.
function recordHistoryStep(key) {
  if (!gestureOwns(key)) {
    recordAdjustmentHistory(key);
    return;
  }
  if (activeHistoryGesture.recorded) return;
  recordAdjustmentHistory(activeHistoryGesture.key, false);
  activeHistoryGesture.recorded = true;
}

/// Adopt the photo's saved history as the head of the timeline.
///
/// `states` is chronological and one longer than `keys` (`keys[i]` turned
/// `states[i]` into `states[i + 1]`). Accepted only on an untouched timeline.
/// The live adjustments stay the head: the sidecar's last state can differ
/// from what the photo opened with.
export function seedHistory(states, keys) {
  if (!currentState.adjustments) return false;
  if (undoStack.length || redoStack.length || historySteps.length) return false;
  if (!Array.isArray(states) || !Array.isArray(keys)) return false;
  if (states.length !== keys.length + 1 || !keys.length) return false;
  const overflow = Math.max(0, keys.length - HISTORY_LIMIT);
  undoStack = states.slice(overflow, -1);
  historySteps = keys.slice(overflow);
  redoStack = [];
  lastHistoryChange = null;
  currentState = { ...currentState, ...historyState(currentState.adjustments) };
  notify();
  return true;
}

/// Take one recorded step out of the timeline, keeping every later edit.
///
/// `index` as `jumpToHistory` takes it (1 = first change). The step's field is
/// restored in every later state up to the next step on the same field, which
/// owns the value from there. The now-duplicate state is dropped and the
/// cursor slides back if it sat after it.
export function dropHistoryStep(index) {
  if (!currentState.adjustments) return false;
  const key = historySteps[index - 1];
  if (!key || key === 'adjustments' || key === 'restored' || key === 'auto') return false;
  const states = timelineStates(currentState.adjustments);
  const before = stepValue(states[index - 1], key);
  let until = historySteps.length;
  for (let at = index; at < historySteps.length; at += 1) {
    if (historySteps[at] === key) {
      until = at;
      break;
    }
  }
  const path = key.split('.');
  const rebuilt = states.map((state, at) =>
    at > index && at <= until ? cloneWithPathUpdate(state, path, before) : state
  );
  rebuilt.splice(index, 1);
  historySteps = [...historySteps.slice(0, index - 1), ...historySteps.slice(index)];
  const cursor = Math.min(undoStack.length >= index ? undoStack.length - 1 : undoStack.length, rebuilt.length - 1);
  undoStack = rebuilt.slice(0, cursor);
  redoStack = rebuilt.slice(cursor + 1).reverse();
  lastHistoryChange = null;
  currentState = {
    ...currentState,
    adjustments: rebuilt[cursor],
    saveState: 'dirty',
    ...historyState(rebuilt[cursor])
  };
  notify({ glide: true });
  return true;
}

/// Move the cursor to `index` (0 = as opened, `historySteps.length` = newest)
/// through the undo/redo stacks, so a jump equals N undos. False when out of
/// range or already current.
export function jumpToHistory(index) {
  if (!currentState.adjustments) return false;
  const total = undoStack.length + redoStack.length;
  if (!Number.isInteger(index) || index < 0 || index > total) return false;
  if (index === undoStack.length) return false;
  let adjustments = currentState.adjustments;
  while (undoStack.length > index) {
    redoStack.push(adjustments);
    adjustments = undoStack.pop();
  }
  while (undoStack.length < index) {
    undoStack.push(adjustments);
    adjustments = redoStack.pop();
  }
  lastHistoryChange = null;
  currentState = { ...currentState, adjustments, saveState: 'dirty', ...historyState(adjustments) };
  notify({ glide: true });
  return true;
}

// Meta of the notify in flight (see getNotifyMeta): set for programmatic
// changes that glide, null for a user drag.
let notifyMeta = null;

// State fields whose change must reach the renderer or re-key the preview; a
// render control missing here freezes the preview. Reference comparison is
// enough because every setter replaces the field it writes.
const RENDER_FIELDS = [
  'photoPath',
  'adjustments',
  'beforeAdjustments',
  'showBaseline',
  'compareMode',
  'cropTool',
  'cropWindow',
  'lookVersion',
  'displayCm',
  'activeLookPack',
  'lrSeamV1',
];
let renderRefs = RENDER_FIELDS.map((field) => currentState[field]);

function renderChanged() {
  const next = RENDER_FIELDS.map((field) => currentState[field]);
  let changed = false;
  for (let index = 0; index < next.length; index += 1) {
    if (!Object.is(next[index], renderRefs[index])) {
      changed = true;
      break;
    }
  }
  renderRefs = next;
  return changed;
}

function notify(meta = null) {
  if (renderChanged()) {
    currentState = { ...currentState, renderRevision: (currentState.renderRevision ?? 0) + 1 };
  }
  notifyMeta = meta;
  try {
    for (const fn of listeners) {
      try {
        fn(currentState);
      } catch (err) {
        // Subscribers must not crash the store. Log and continue.
        console.error('[manual-edit:state] subscriber threw', err);
      }
    }
  } finally {
    notifyMeta = null;
  }
}

/// Meta of the notify in flight; null outside a dispatch or for a user change.
export function getNotifyMeta() {
  return notifyMeta;
}

/// Subscribe to state changes. Returns an unsubscribe function.
export function subscribe(fn) {
  listeners.add(fn);
  // Fire once so the view renders the initial state.
  try {
    fn(currentState);
  } catch (err) {
    console.error('[manual-edit:state] initial subscriber threw', err);
  }
  return () => listeners.delete(fn);
}

export function getState() {
  return currentState;
}

/// Reset the store back to "no photo loaded".
export function reset() {
  variantHistories.clear();
  // Keep display colour management (a view preference) and the look mirror:
  // the backend keeps the look across photo swaps, so dropping the mirror
  // would desync UI from render.
  clearHistory();
  const outgoing = currentState.openingPreviewUrl;
  currentState = {
    ...EMPTY_STATE,
    displayCm: currentState.displayCm,
    styleLook: currentState.styleLook,
    lookVersion: currentState.lookVersion,
    compareMode: currentState.compareMode,
    splitPosition: currentState.splitPosition,
    referencePhoto: currentState.referencePhoto,
    showReference: currentState.showReference,
    referenceCandidate: currentState.referenceCandidate,
    referenceLocked: currentState.referenceLocked,
    // Keep the request order monotonic across photos: the preview compares it
    // with the last revision it published.
    renderRevision: currentState.renderRevision
  };
  releaseObjectUrl(outgoing);
  notify();
}

export const ADJUSTMENTS_FROM_USER = 'user';
export const ADJUSTMENTS_FROM_DISK = 'disk';

function owesSave(origin) {
  return origin === ADJUSTMENTS_FROM_USER;
}

/// Replace adjustments wholesale (shallow clone, for === compares).
/// `ADJUSTMENTS_FROM_DISK` marks it saved, `ADJUSTMENTS_FROM_USER` owes a save.
/// `historyKey` labels the step instead of "all settings".
export function setAdjustments(
  adjustments,
  meta = null,
  origin = ADJUSTMENTS_FROM_USER,
  historyKey = 'adjustments'
) {
  if (currentState.adjustments !== adjustments) {
    // A drag that replaces the whole develop at every sample (Mood) opens a
    // gesture on its key: one step for the drag.
    if (gestureOwns(historyKey)) recordHistoryStep(historyKey);
    else recordAdjustmentHistory(historyKey, false);
  }
  const dirty = !!adjustments && owesSave(origin);
  currentState = {
    ...currentState,
    adjustments: adjustments ? { ...adjustments } : null,
    saveState: dirty ? 'dirty' : 'saved',
    ...historyState(adjustments)
  };
  notify(meta);
}

/// Update one top-level field; nested fields go through `setAdjustmentsPath`.
export function setAdjustmentField(field, value, meta = null, origin = ADJUSTMENTS_FROM_USER) {
  if (!currentState.adjustments) return;
  if (currentState.adjustments[field] === value) return;
  recordHistoryStep(field);
  const nextField = { ...currentState.adjustments, [field]: value };
  if (field === 'camera_profile' && origin === ADJUSTMENTS_FROM_USER) {
    nextField.film_simulation = null;
    nextField.camera_profile_source = null;
  }
  currentState = {
    ...currentState,
    adjustments: nextField,
    saveState: owesSave(origin) ? 'dirty' : currentState.saveState,
    ...historyState(nextField)
  };
  notify(meta);
}

function sameLens(left, right) {
  if (left === right) return true;
  if (!left || !right || typeof left !== 'object' || typeof right !== 'object') return false;
  const keys = Object.keys(left);
  return keys.length === Object.keys(right).length
    && keys.every((key) => key in right && sameLens(left[key], right[key]));
}

function withDepthRef(masks, depthRef) {
  if (!Array.isArray(masks)) return masks;
  let changed = false;
  const next = masks.map((mask) => {
    if (mask?.DepthRange && mask.DepthRange.depth_ref !== depthRef) {
      changed = true;
      return { DepthRange: { ...mask.DepthRange, depth_ref: depthRef } };
    }
    if (mask?.Combined) {
      const components = withDepthRef(mask.Combined.components, depthRef);
      if (components !== mask.Combined.components) {
        changed = true;
        return { Combined: { ...mask.Combined, components } };
      }
    }
    return mask;
  });
  return changed ? next : masks;
}

/// Align the active owner's same-lens history with its derived depth map.
export function syncDerivedDepthRef(photoPath, lensCorrections, depthRef, maskOwner = null) {
  if (!depthRef || currentState.photoPath !== photoPath) return false;
  const active = currentState.photoVariants.find((variant) => variant.variantId === currentState.activeVariantId);
  const owner = active && active.kind !== 'master' ? active.variantId : null;
  if (owner !== maskOwner) return false;
  const update = (adjustments) => {
    if (!adjustments || !sameLens(adjustments.lens_corrections, lensCorrections)) return adjustments;
    const masks = withDepthRef(adjustments.masks, depthRef);
    return masks === adjustments.masks ? adjustments : { ...adjustments, masks };
  };
  if (!sameLens(currentState.adjustments?.lens_corrections, lensCorrections)) return false;
  const adjustments = update(currentState.adjustments);
  const nextUndo = undoStack.map(update);
  const nextRedo = redoStack.map(update);
  const changed = adjustments !== currentState.adjustments
    || nextUndo.some((state, index) => state !== undoStack[index])
    || nextRedo.some((state, index) => state !== redoStack[index]);
  if (!changed) return false;
  undoStack = nextUndo;
  redoStack = nextRedo;
  currentState = {
    ...currentState,
    adjustments,
    saveState: adjustments === currentState.adjustments ? currentState.saveState : 'dirty',
    ...historyState(adjustments)
  };
  notify();
  return true;
}

/// Update a nested field by dot-path (`"hsl.red.saturation"`), cloning every
/// layer touched so === compares hold.
export function setAdjustmentsPath(path, value, meta = null) {
  setAdjustmentsPaths([[path, value]], path, meta);
}

/// Apply several `[path, value]` updates as one change labelled `key`.
/// Separate writes would notify synchronously each time and render
/// intermediate states (new hue, old saturation).
export function setAdjustmentsPaths(entries, key, meta = null) {
  if (!currentState.adjustments) return;
  let nextAdj = currentState.adjustments;
  for (const [path, value] of entries) {
    nextAdj = cloneWithPathUpdate(nextAdj, path.split('.'), value);
  }
  if (nextAdj === currentState.adjustments) return;
  recordHistoryStep(key);
  currentState = {
    ...currentState,
    adjustments: nextAdj,
    saveState: 'dirty',
    ...historyState(nextAdj)
  };
  notify(meta);
}

function cloneWithPathUpdate(obj, keys, value) {
  if (keys.length === 0) return value;
  const [head, ...rest] = keys;
  const current = obj?.[head];
  const nextChild = cloneWithPathUpdate(current ?? {}, rest, value);
  if (nextChild === current) return obj;
  return { ...obj, [head]: nextChild };
}

function photoBase(payload) {
  const base = payload.base_adjustments ?? payload.adjustments;
  return base ? { ...base } : null;
}

/// Populate the store from an `open_render_session` response payload.
export function adoptPhoto(payload) {
  variantHistories.clear();
  clearHistory();
  currentState = {
    ...currentState,
    photoPath: payload.photo_path,
    renderedSource: payload.rendered_source ?? false,
    sensorMosaic: payload.sensor_mosaic ?? true,
    denoiseHeld: !!payload.denoise_held,
    denoisePending: false,
    unsupportedIncrementalWb: payload.unsupported_incremental_wb ?? false,
    width: payload.width,
    height: payload.height,
    cameraMake: payload.camera_make ?? null,
    cameraModel: payload.camera_model ?? null,
    captureMetadata: payload.capture_metadata ?? null,
    // Resolved lens name, and whether its corrections come from the photo's
    // own data, the lens database or both; null when nothing resolved.
    lensProfileName: payload.lens_profile_name ?? null,
    lensProfileSource: payload.lens_profile_source ?? null,
    shotFilmSimulation: payload.shot_film_simulation ?? null,
    xmpLoaded: !!payload.xmp_loaded,
    xmpLoadError: payload.xmp_load_error ?? null,
    savedRenderVersion: payload.saved_render_version ?? null,
    renderVersion: payload.render_version ?? null,
    adjustments: payload.adjustments ? { ...payload.adjustments } : null,
    photoVariants: [],
    activeVariantId: null,
    baselineAdjustments: payload.adjustments ? { ...payload.adjustments } : null,
    baseAdjustments: photoBase(payload),
    beforeAdjustments: photoBase(payload),
    beforeVersionId: null,
    showBaseline: false,
    // As-shot Kelvin, shown while `adjustments.temperature` holds the As-Shot
    // sentinel (<= 0). 0 = degenerate estimate: the slider falls back to 5500.
    asShotTemperature: payload.as_shot_temperature ?? 0,
    asShotTint: payload.as_shot_tint ?? 0,
    loading: false,
    openingPhotoPath: null,
    error: null,
    // The backend re-classifies the new photo on its next styled render;
    // styleLook persists.
    detectedScene: null,
    // Previous photo's tables; the next settled frame republishes them.
    colourTables: [],
    saveState: 'saved',
    ...historyState()
  };
  notify();
}

export function undo({ glide = true } = {}) {
  if (!undoStack.length || !currentState.adjustments) return false;
  const previous = undoStack.pop();
  redoStack.push(currentState.adjustments);
  lastHistoryChange = null;
  currentState = { ...currentState, adjustments: previous, saveState: 'dirty', ...historyState(previous) };
  notify({ glide });
  return true;
}

export function redo({ glide = true } = {}) {
  if (!redoStack.length || !currentState.adjustments) return false;
  const next = redoStack.pop();
  undoStack.push(currentState.adjustments);
  lastHistoryChange = null;
  currentState = { ...currentState, adjustments: next, saveState: 'dirty', ...historyState(next) };
  notify({ glide });
  return true;
}

export function canUndo() {
  return undoStack.length > 0;
}

export function canRedo() {
  return redoStack.length > 0;
}

/// Before/after view on or off; turning it on closes the reference view. The
/// edit state is untouched.
export function setShowBaseline(on) {
  const next = !!on && !!currentState.beforeAdjustments && !currentState.cropTool;
  if (currentState.showBaseline === next && !(next && currentState.showReference)) return;
  currentState = {
    ...currentState,
    showBaseline: next,
    showReference: next ? false : currentState.showReference,
  };
  notify();
}

/// The eye: the before alone, or back to the edit.
export function toggleBaseline() {
  if (currentState.showBaseline && currentState.compareMode === 'full') {
    setShowBaseline(false);
    return;
  }
  setCompareMode('full');
}

export const COMPARE_MODES = ['full', 'side', 'side-tb', 'split', 'split-tb'];
const COMPARE_CYCLE = ['side', 'side-tb', 'split', 'split-tb'];

/// Pick how the before/after view composes (one of `COMPARE_MODES`) and show it.
export function setCompareMode(mode) {
  const compareMode = COMPARE_MODES.includes(mode) ? mode : 'full';
  if (currentState.compareMode !== compareMode) {
    currentState = { ...currentState, compareMode };
    notify();
  }
  setShowBaseline(true);
}

/// Y: the composed views in turn, then back to the edit.
export function cycleCompareMode() {
  if (!currentState.beforeAdjustments) return;
  const at = currentState.showBaseline ? COMPARE_CYCLE.indexOf(currentState.compareMode) : -1;
  if (at === COMPARE_CYCLE.length - 1) {
    setShowBaseline(false);
    return;
  }
  setCompareMode(COMPARE_CYCLE[at + 1]);
}

/// Compare against a history step (`index` as `jumpToHistory` takes it), or
/// against the photo base again with `null`.
export function setBeforeFromHistory(index) {
  setBefore(index === null ? null : timelineStates(currentState.adjustments)[index]);
}

/// Compare against any develop of the photo, or the photo base with `null`.
export function setBefore(adjustments, beforeVersionId = null) {
  const before = adjustments ?? currentState.baseAdjustments;
  if (!before || before === currentState.beforeAdjustments) return;
  currentState = { ...currentState, beforeAdjustments: before, beforeVersionId };
  currentState = { ...currentState, ...historyState() };
  notify();
}

/// Show `photo` (`{ assetId, path }`) beside the developed one, locked: it
/// follows the previous photo only once unlocked.
export function setReferencePhoto(photo, locked = true) {
  const referencePhoto = photo?.assetId ? { assetId: photo.assetId, path: photo.path } : null;
  currentState = {
    ...currentState,
    referencePhoto,
    referenceLocked: locked,
    showReference: !!referencePhoto && !currentState.cropTool,
    showBaseline: referencePhoto ? false : currentState.showBaseline,
  };
  notify();
}

export function setReferenceLocked(on) {
  const referenceLocked = !!on;
  if (currentState.referenceLocked === referenceLocked) return;
  currentState = {
    ...currentState,
    referenceLocked,
    // Unlocking takes up the photo it follows right away.
    referencePhoto:
      !referenceLocked && currentState.referenceCandidate
        ? currentState.referenceCandidate
        : currentState.referencePhoto,
  };
  notify();
}

export function setReferenceCandidate(photo) {
  const referenceCandidate = photo?.assetId ? { assetId: photo.assetId, path: photo.path } : null;
  if (referenceCandidate?.assetId === currentState.referenceCandidate?.assetId) return;
  const follows = !currentState.referenceLocked && !!referenceCandidate;
  currentState = {
    ...currentState,
    referenceCandidate,
    referencePhoto: follows ? referenceCandidate : currentState.referencePhoto,
  };
  notify();
}

/// Shift+R: the reference view on or off, on the chosen reference or else
/// on the photo developed before this one.
export function toggleReferenceView() {
  if (currentState.showReference) {
    setShowReference(false);
    return;
  }
  if (currentState.referencePhoto) setShowReference(true);
  else setReferencePhoto(currentState.referenceCandidate);
}

export function setShowReference(on) {
  const next = !!on && !!currentState.referencePhoto && !currentState.cropTool;
  if (currentState.showReference === next) return;
  currentState = {
    ...currentState,
    showReference: next,
    showBaseline: next ? false : currentState.showBaseline,
  };
  notify();
}

export function setSplitPosition(position) {
  const splitPosition = Math.max(0, Math.min(1, Number(position) || 0));
  if (currentState.splitPosition === splitPosition) return;
  currentState = { ...currentState, splitPosition };
  notify();
}

export function startDevelopSave(photoPath, activeVariantId) {
  if (currentState.photoPath !== photoPath || currentState.activeVariantId !== activeVariantId) return false;
  currentState = { ...currentState, saveState: 'saving', saveError: '' };
  notify();
  return true;
}

// `xmpWritten`: the save wrote the photo's XMP. One kept in the catalog only
// (a read-only folder) leaves the sidecar beside the photo as it was.
export function finishDevelopSave(adjustments, photoPath, activeVariantId, xmpWritten = true) {
  if (currentState.photoPath !== photoPath || currentState.activeVariantId !== activeVariantId) return false;
  const stillCurrent = currentState.adjustments === adjustments;
  currentState = {
    ...currentState,
    baselineAdjustments: adjustments ? { ...adjustments } : null,
    xmpLoaded: activeVariantId || !xmpWritten ? currentState.xmpLoaded : !!adjustments,
    savedRenderVersion: activeVariantId ? currentState.savedRenderVersion : currentState.renderVersion,
    saveState: stillCurrent ? 'saved' : 'dirty',
  };
  notify();
  return stillCurrent;
}

export function failDevelopSave(photoPath, activeVariantId, error = '') {
  if (currentState.photoPath !== photoPath || currentState.activeVariantId !== activeVariantId) return false;
  currentState = { ...currentState, saveState: 'error', saveError: String(error?.message ?? error) };
  notify();
  return true;
}

export function variantHistoryAdjustments(variantId) {
  const held = variantId === currentState.activeVariantId ? { undoStack, redoStack } : variantHistories.get(variantId);
  return held ? [...held.undoStack, ...held.redoStack] : [];
}

export function setPhotoVariants(variants, activeVariantId = null, adoptAdjustments = false) {
  const rows = Array.isArray(variants) ? variants.map((variant) => ({ ...variant })) : [];
  const wanted = activeVariantId || currentState.activeVariantId;
  const active = wanted && rows.some((variant) => variant.variantId === wanted)
    ? wanted
    : rows[0]?.variantId ?? null;
  const selected = adoptAdjustments && rows.find((variant) => variant.variantId === active);
  const outgoing = currentState.activeVariantId || rows.find((row) => row.kind === 'master')?.variantId;
  if (selected && active !== outgoing) {
    if (outgoing) {
      variantHistories.set(outgoing, { undoStack, redoStack, historySteps });
    }
    clearHistory();
    const held = variantHistories.get(active);
    if (held) ({ undoStack, redoStack, historySteps } = held);
  }
  currentState = {
    ...currentState,
    photoVariants: rows,
    activeVariantId: active,
    ...(selected ? {
      adjustments: selected.adjustments,
      baselineAdjustments: selected.adjustments,
      beforeAdjustments: currentState.baseAdjustments ?? selected.adjustments,
      beforeVersionId: null,
      showBaseline: false,
      saveState: 'saved',
      ...historyState(selected.adjustments),
    } : {}),
  };
  notify(selected ? { glide: false } : null);
}

export function setLoading(on) {
  if (currentState.loading === on) return;
  currentState = { ...currentState, loading: !!on };
  notify();
}

export function beginPhotoOpen(photoPath) {
  const outgoing = currentState.openingPreviewUrl;
  currentState = {
    ...currentState,
    openingPhotoPath: photoPath || null,
    openingPreviewUrl: null,
    openingPreviewPath: null,
    loading: true,
    error: null,
  };
  releaseObjectUrl(outgoing);
  notify();
}

export function setOpeningPreview(url, photoPath = null) {
  if (currentState.openingPreviewUrl === url) return;
  const outgoing = currentState.openingPreviewUrl;
  retainObjectUrl(url);
  currentState = {
    ...currentState,
    openingPreviewUrl: url || null,
    openingPreviewPath: url ? photoPath || null : null,
  };
  releaseObjectUrl(outgoing);
  notify();
}

export function setError(message) {
  const outgoing = currentState.openingPreviewUrl;
  currentState = {
    ...currentState,
    error: message ?? null,
    loading: false,
    openingPhotoPath: null,
    openingPreviewUrl: null,
    openingPreviewPath: null,
  };
  releaseObjectUrl(outgoing);
  notify();
}

/// Mirror the loaded look (null on clear) and bump `lookVersion`.
export function setStyleLook(info) {
  currentState = {
    ...currentState,
    styleLook: info ?? null,
    lookVersion: currentState.lookVersion + 1
  };
  notify();
}

export function setAiDenoiseStrength(value, defaultModel = 'tree_net') {
  if (!currentState.adjustments || currentState.renderedSource) return;
  const strength = Math.max(0, Math.min(100, Number(value) || 0));
  const previous = currentState.adjustments.ai_denoise;
  const preferred = ['tree_net', 'ansel', 'raw_nind'].includes(defaultModel) ? defaultModel : 'tree_net';
  const model = previous?.enabled ? previous.model || 'tree_net' : preferred;
  setAdjustmentField('ai_denoise', { enabled: strength > 0, strength, model });
}

/// Toggle display colour management (default off = assume sRGB).
export function setDisplayCm(on) {
  const next = !!on;
  if (currentState.displayCm === next) return;
  currentState = { ...currentState, displayCm: next };
  notify();
}

export function setCropTool(on, window = null) {
  const next = !!on;
  const cropWindow = next ? window : null;
  if (currentState.cropTool === next && String(currentState.cropWindow) === String(cropWindow)) return;
  // The crop tool owns the viewer: the compare views step aside until it closes.
  currentState = {
    ...currentState,
    cropTool: next,
    cropWindow,
    showBaseline: next ? false : currentState.showBaseline,
    showReference: next ? false : currentState.showReference,
  };
  notify();
}

export function setLrSeamV1(on) {
  const next = !!on;
  if (currentState.lrSeamV1 === next) return;
  currentState = { ...currentState, lrSeamV1: next };
  notify();
}

/// Mirror the legacy imported-style slot so activation forces a preview render.
export function setActiveLookPack(key) {
  const next = key || null;
  if (currentState.activeLookPack === next) return;
  currentState = { ...currentState, activeLookPack: next };
  notify();
}

/// Record the backend-detected scene for the current photo (look-loop readout).
export function setDetectedScene(scene) {
  const next = scene || null;
  if (currentState.detectedScene === next) return;
  currentState = { ...currentState, detectedScene: next };
  notify();
}

/// Rows arrive ordered and already filtered to what moves a pixel. A readout
/// naming another photo is a leftover from before a navigation: dropped.
export function setColourTables(readout) {
  const open = String(currentState.photoPath || '');
  const rows = readout && String(readout.photoId || '') === open
    ? (readout.tables || [])
    : [];
  if (contentIdentity(currentState.colourTables) === contentIdentity(rows)) return;
  currentState = { ...currentState, colourTables: rows };
  notify();
}

/// Lens model re-resolved by `set_lens_override`, and where its corrections
/// come from; null when none matched.
// The open photo's AI denoise is computing: its frames arrive without the plane.
export function setDenoisePending(pending) {
  const next = !!pending;
  if (!!currentState.denoisePending === next) return;
  currentState = { ...currentState, denoisePending: next };
  notify();
}

export function setLensProfileName(name, source = null) {
  const next = name || null;
  const nextSource = next ? source : null;
  if (currentState.lensProfileName === next && currentState.lensProfileSource === nextSource) return;
  currentState = { ...currentState, lensProfileName: next, lensProfileSource: nextSource };
  notify();
}
