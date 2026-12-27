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

const STORAGE_KEY = 'redlnx.shortcuts.v1';
const IS_MAC = /Mac/.test(globalThis.navigator?.userAgent ?? '');

const ACTIONS = [
  { id: 'global.palette', labelKey: 'shortcuts.actions.palette', context: 'global', defaultShortcut: 'Ctrl+KeyK' },
  { id: 'global.search', labelKey: 'catalog.searchAction', context: 'global', defaultShortcut: 'Ctrl+KeyF' },
  { id: 'global.overlay', labelKey: 'shortcuts.actions.overlay', context: 'global', defaultShortcut: 'Shift+Slash' },
  { id: 'global.home', labelKey: 'shortcuts.actions.home', context: 'global', defaultShortcut: 'Ctrl+Digit1' },
  { id: 'global.train', labelKey: 'shortcuts.actions.train', context: 'global', defaultShortcut: 'Ctrl+Digit2' },
  { id: 'global.styles', labelKey: 'shortcuts.actions.styles', context: 'global', defaultShortcut: 'Ctrl+Digit3' },
  { id: 'global.batch', labelKey: 'shortcuts.actions.batch', context: 'global', defaultShortcut: 'Ctrl+Digit5' },
  { id: 'global.settings', labelKey: 'shortcuts.actions.settings', context: 'global', defaultShortcut: 'Ctrl+Digit6' },
  { id: 'global.selectFolders', labelKey: 'shortcuts.actions.selectFolders', context: 'global', defaultShortcut: 'Ctrl+KeyO' },
  { id: 'global.import', labelKey: 'home.importAction', context: 'global', defaultShortcut: '' },
  { id: 'global.print', labelKey: 'shortcuts.actions.print', context: 'global', defaultShortcut: 'Ctrl+KeyP' },
  // F11 is reserved by macOS Show Desktop; Cmd+Shift+F is conflict-free across all presets.
  { id: 'global.secondWindow', labelKey: 'shortcuts.actions.secondWindow', context: 'global', defaultShortcut: IS_MAC ? 'Ctrl+Shift+KeyF' : 'F11' },
  { id: 'global.dismiss', labelKey: 'shortcuts.actions.dismiss', context: 'global', defaultShortcut: 'Escape', hidden: true },
  { id: 'home.resumeDevelop', labelKey: 'shortcuts.actions.resumeDevelop', context: 'home', defaultShortcut: 'KeyD' },
  { id: 'cull.selectAll', labelKey: 'shortcuts.actions.selectAll', context: 'cull', defaultShortcut: 'Ctrl+KeyA' },
  { id: 'cull.rating0', labelKey: 'shortcuts.actions.rating0', context: 'cull', defaultShortcut: 'Digit0' },
  { id: 'cull.rating1', labelKey: 'shortcuts.actions.rating1', context: 'cull', defaultShortcut: 'Digit1' },
  { id: 'cull.rating2', labelKey: 'shortcuts.actions.rating2', context: 'cull', defaultShortcut: 'Digit2' },
  { id: 'cull.rating3', labelKey: 'shortcuts.actions.rating3', context: 'cull', defaultShortcut: 'Digit3' },
  { id: 'cull.rating4', labelKey: 'shortcuts.actions.rating4', context: 'cull', defaultShortcut: 'Digit4' },
  { id: 'cull.rating5', labelKey: 'shortcuts.actions.rating5', context: 'cull', defaultShortcut: 'Digit5' },
  { id: 'cull.colorRed', labelKey: 'shortcuts.actions.colorRed', context: 'cull', defaultShortcut: 'Digit6' },
  { id: 'cull.colorYellow', labelKey: 'shortcuts.actions.colorYellow', context: 'cull', defaultShortcut: 'Digit7' },
  { id: 'cull.colorGreen', labelKey: 'shortcuts.actions.colorGreen', context: 'cull', defaultShortcut: 'Digit8' },
  { id: 'cull.colorBlue', labelKey: 'shortcuts.actions.colorBlue', context: 'cull', defaultShortcut: 'Digit9' },
  { id: 'cull.pick', labelKey: 'shortcuts.actions.pick', context: 'cull', defaultShortcut: 'KeyP' },
  { id: 'cull.reject', labelKey: 'shortcuts.actions.reject', context: 'cull', defaultShortcut: 'KeyX' },
  { id: 'cull.unflag', labelKey: 'shortcuts.actions.unflag', context: 'cull', defaultShortcut: 'KeyU' },
  { id: 'cull.zoomIn', labelKey: 'shortcuts.actions.gridZoomIn', context: 'cull', defaultShortcut: 'Shift+Equal' },
  { id: 'cull.zoomOut', labelKey: 'shortcuts.actions.gridZoomOut', context: 'cull', defaultShortcut: 'Minus' },
  { id: 'cull.previous', labelKey: 'shortcuts.actions.previousPhoto', context: 'cull', defaultShortcut: 'ArrowLeft', allowRepeat: true },
  { id: 'cull.next', labelKey: 'shortcuts.actions.nextPhoto', context: 'cull', defaultShortcut: 'ArrowRight', allowRepeat: true },
  { id: 'cull.copySettings', labelKey: 'shortcuts.actions.copySettings', context: 'cull', defaultShortcut: 'Ctrl+KeyC' },
  { id: 'cull.pasteSettings', labelKey: 'shortcuts.actions.pasteSettings', context: 'cull', defaultShortcut: 'Ctrl+KeyV' },
  { id: 'cull.viewerInfo', labelKey: 'shortcuts.actions.viewerInfo', context: 'cull', defaultShortcut: 'KeyI' },
  { id: 'cull.editExternal', labelKey: 'shortcuts.actions.editExternal', context: 'cull', defaultShortcut: 'Ctrl+KeyE' },
  { id: 'cull.rename', labelKey: 'catalog.renamePhotos', context: 'cull', defaultShortcut: 'Shift+KeyN' },
  { id: 'cull.develop', labelKey: 'shortcuts.actions.developPhoto', context: 'cull', defaultShortcut: 'KeyD' },
  { id: 'cull.targetCollection', labelKey: 'shortcuts.actions.targetCollection', context: 'cull', defaultShortcut: 'KeyB' },
  { id: 'develop.beforeAfter', labelKey: 'shortcuts.actions.beforeAfter', context: 'develop', defaultShortcut: 'Backslash', kind: 'hold' },
  { id: 'develop.compareCycle', labelKey: 'shortcuts.actions.compareCycle', context: 'develop', defaultShortcut: 'KeyY' },
  { id: 'develop.referenceView', labelKey: 'shortcuts.actions.referenceView', context: 'develop', defaultShortcut: 'Shift+KeyR' },
  { id: 'develop.clipping', labelKey: 'shortcuts.actions.clipping', context: 'develop', defaultShortcut: 'KeyJ' },
  { id: 'develop.softProof', labelKey: 'shortcuts.actions.softProof', context: 'develop', defaultShortcut: '' },
  { id: 'develop.temporaryZoom', labelKey: 'shortcuts.actions.temporaryZoom', context: 'develop', defaultShortcut: 'Space', kind: 'hold' },
  { id: 'develop.brushLarger', labelKey: 'shortcuts.actions.brushLarger', context: 'develop', defaultShortcut: 'BracketRight' },
  { id: 'develop.brushSmaller', labelKey: 'shortcuts.actions.brushSmaller', context: 'develop', defaultShortcut: 'BracketLeft' },
  { id: 'develop.brushSofter', labelKey: 'shortcuts.actions.brushSofter', context: 'develop', defaultShortcut: 'Shift+BracketRight' },
  { id: 'develop.brushHarder', labelKey: 'shortcuts.actions.brushHarder', context: 'develop', defaultShortcut: 'Shift+BracketLeft' },
  // `inHand`: it answers only while a brush is in hand, and then before the
  // action that has the same key the rest of the time.
  { id: 'develop.brushResize', labelKey: 'shortcuts.actions.brushResize', context: 'develop', defaultShortcut: 'Shift', kind: 'hold', inHand: true },
  { id: 'develop.brushStraight', labelKey: 'shortcuts.actions.brushStraight', context: 'develop', defaultShortcut: 'KeyV', kind: 'hold', inHand: true },
  // The mask picker at the pointer, its join already chosen by the modifier
  // held with the right click.
  { id: 'develop.maskAdd', labelKey: 'shortcuts.actions.maskAdd', context: 'develop', defaultShortcut: 'Shift+RightClick' },
  { id: 'develop.maskSubtract', labelKey: 'shortcuts.actions.maskSubtract', context: 'develop', defaultShortcut: 'Alt+RightClick' },
  { id: 'develop.maskIntersect', labelKey: 'shortcuts.actions.maskIntersect', context: 'develop', defaultShortcut: 'Alt+Shift+RightClick' },
  { id: 'develop.undo', labelKey: 'shortcuts.actions.undo', context: 'develop', defaultShortcut: 'Ctrl+KeyZ' },
  { id: 'train.undo', labelKey: 'shortcuts.actions.undo', context: 'train', defaultShortcut: 'Ctrl+KeyZ' },
  { id: 'develop.redo', labelKey: 'shortcuts.actions.redo', context: 'develop', defaultShortcut: 'Ctrl+Shift+KeyZ' },
  { id: 'develop.previous', labelKey: 'shortcuts.actions.previousPhoto', context: 'develop', defaultShortcut: 'ArrowLeft', allowRepeat: true },
  { id: 'develop.next', labelKey: 'shortcuts.actions.nextPhoto', context: 'develop', defaultShortcut: 'ArrowRight', allowRepeat: true },
  // Grading inside develop, on the same keys as cull: the dispatcher picks by
  // context, so the two sets never collide.
  { id: 'develop.selectAll', labelKey: 'shortcuts.actions.selectAll', context: 'develop', defaultShortcut: 'Ctrl+KeyA' },
  { id: 'develop.rating0', labelKey: 'shortcuts.actions.rating0', context: 'develop', defaultShortcut: 'Digit0' },
  { id: 'develop.rating1', labelKey: 'shortcuts.actions.rating1', context: 'develop', defaultShortcut: 'Digit1' },
  { id: 'develop.rating2', labelKey: 'shortcuts.actions.rating2', context: 'develop', defaultShortcut: 'Digit2' },
  { id: 'develop.rating3', labelKey: 'shortcuts.actions.rating3', context: 'develop', defaultShortcut: 'Digit3' },
  { id: 'develop.rating4', labelKey: 'shortcuts.actions.rating4', context: 'develop', defaultShortcut: 'Digit4' },
  { id: 'develop.rating5', labelKey: 'shortcuts.actions.rating5', context: 'develop', defaultShortcut: 'Digit5' },
  { id: 'develop.colorRed', labelKey: 'shortcuts.actions.colorRed', context: 'develop', defaultShortcut: 'Digit6' },
  { id: 'develop.colorYellow', labelKey: 'shortcuts.actions.colorYellow', context: 'develop', defaultShortcut: 'Digit7' },
  { id: 'develop.colorGreen', labelKey: 'shortcuts.actions.colorGreen', context: 'develop', defaultShortcut: 'Digit8' },
  { id: 'develop.colorBlue', labelKey: 'shortcuts.actions.colorBlue', context: 'develop', defaultShortcut: 'Digit9' },
  { id: 'develop.pick', labelKey: 'shortcuts.actions.pick', context: 'develop', defaultShortcut: 'KeyP' },
  { id: 'develop.reject', labelKey: 'shortcuts.actions.reject', context: 'develop', defaultShortcut: 'KeyX' },
  { id: 'develop.unflag', labelKey: 'shortcuts.actions.unflag', context: 'develop', defaultShortcut: 'KeyU' },
  { id: 'develop.copySettings', labelKey: 'shortcuts.actions.copySettings', context: 'develop', defaultShortcut: 'Ctrl+KeyC' },
  { id: 'develop.pasteSettings', labelKey: 'shortcuts.actions.pasteSettings', context: 'develop', defaultShortcut: 'Ctrl+KeyV' },
  { id: 'develop.pasteDirect', labelKey: 'manualEdit.pasteSettings.direct', context: 'develop', defaultShortcut: '' },
  { id: 'develop.newVariant', labelKey: 'manualEdit.variants.new', context: 'develop', defaultShortcut: 'Ctrl+KeyN' },
  { id: 'develop.previousCopy', labelKey: 'manualEdit.clipboard.previous', context: 'develop', defaultShortcut: '' },
  { id: 'develop.nextCopy', labelKey: 'manualEdit.clipboard.next', context: 'develop', defaultShortcut: '' },
  { id: 'develop.editExternal', labelKey: 'shortcuts.actions.editExternal', context: 'develop', defaultShortcut: 'Ctrl+KeyE' },
  { id: 'develop.saveXmp', labelKey: 'shortcuts.actions.saveXmp', context: 'develop', defaultShortcut: null },
  { id: 'develop.export', labelKey: 'shortcuts.actions.export', context: 'develop', defaultShortcut: 'KeyE' },
  { id: 'develop.resetXmp', labelKey: 'shortcuts.actions.resetXmp', context: 'develop', defaultShortcut: null },
  { id: 'develop.resetPhoto', labelKey: 'shortcuts.actions.resetPhoto', context: 'develop', defaultShortcut: null },
  { id: 'develop.filmNegative', labelKey: 'shortcuts.actions.filmNegative', context: 'develop', defaultShortcut: null },
  { id: 'develop.photoInfo', labelKey: 'shortcuts.actions.photoInfo', context: 'develop', defaultShortcut: 'Shift+KeyI' },
  { id: 'develop.cropTool', labelKey: 'shortcuts.actions.cropTool', context: 'develop', defaultShortcut: 'KeyR' },
  { id: 'develop.cropConfirm', labelKey: 'shortcuts.actions.cropConfirm', context: 'develop', defaultShortcut: 'Enter' },
  { id: 'develop.cropLockRatio', labelKey: 'shortcuts.actions.cropLockRatio', context: 'develop', defaultShortcut: 'KeyL' },
  { id: 'develop.cropGuide', labelKey: 'shortcuts.actions.cropGuide', context: 'develop', defaultShortcut: 'KeyO' },
  { id: 'develop.autoStraighten', labelKey: 'shortcuts.actions.autoStraighten', context: 'develop', defaultShortcut: 'Shift+KeyA' },
  { id: 'develop.autoDevelop', labelKey: 'manualEdit.actions.autoEdit', context: 'develop', defaultShortcut: 'KeyA' },
  { id: 'develop.wbEyedropper', labelKey: 'shortcuts.actions.wbEyedropper', context: 'develop', defaultShortcut: '' },
  // Hold-to-edit levers. Exposure is KeyV because KeyE is Export. Temperature
  // and the grading wheels are excluded: their mappings live in their
  // components.
  { id: 'develop.holdExposure', labelKey: 'shortcuts.actions.holdExposure', context: 'develop', defaultShortcut: 'KeyV', kind: 'hold' },
  { id: 'develop.holdContrast', labelKey: 'shortcuts.actions.holdContrast', context: 'develop', defaultShortcut: 'KeyC', kind: 'hold' },
  { id: 'develop.holdTint', labelKey: 'shortcuts.actions.holdTint', context: 'develop', defaultShortcut: 'KeyI', kind: 'hold' },
  { id: 'develop.holdHighlights', labelKey: 'shortcuts.actions.holdHighlights', context: 'develop', defaultShortcut: 'KeyH', kind: 'hold' },
  { id: 'develop.holdShadows', labelKey: 'shortcuts.actions.holdShadows', context: 'develop', defaultShortcut: 'KeyS', kind: 'hold' },
  { id: 'develop.holdWhites', labelKey: 'shortcuts.actions.holdWhites', context: 'develop', defaultShortcut: 'KeyW', kind: 'hold' },
  { id: 'develop.holdBlacks', labelKey: 'shortcuts.actions.holdBlacks', context: 'develop', defaultShortcut: 'KeyB', kind: 'hold' },
  { id: 'develop.holdSaturation', labelKey: 'shortcuts.actions.holdSaturation', context: 'develop', defaultShortcut: 'KeyT', kind: 'hold' },
  { id: 'develop.holdVibrance', labelKey: 'shortcuts.actions.holdVibrance', context: 'develop', defaultShortcut: 'KeyF', kind: 'hold' },
];

const actionById = new Map(ACTIONS.map((action) => [action.id, Object.freeze({ ...action })]));
const handlers = new Map();
const subscribers = new Set();
const held = new Map();
// The physical key that started each hold: it alone ends it.
const heldKeys = new Map();
let overrides = loadOverrides();
let installed = false;
let registryRevision = 0;

function loadOverrides() {
  try {
    const parsed = JSON.parse(localStorage.getItem(STORAGE_KEY) || '{}');
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {};
    return Object.fromEntries(
      Object.entries(parsed).filter(([id, shortcut]) => actionById.has(id) && typeof shortcut === 'string'),
    );
  } catch (_) {
    return {};
  }
}

function publish() {
  registryRevision += 1;
  for (const run of subscribers) run(registryRevision);
}

function persist() {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(overrides));
  } catch (_) {
    return;
  }
}

const TEXT_TARGET = 'textarea, select, [contenteditable="true"], [role="textbox"], [data-shortcut-capture]';
// The input types that take no text, each with the plain keys it keeps. A
// webview can leave the focus on one of them after a click on something else.
const INPUT_KEYS = {
  range: ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown'],
  checkbox: ['Space'],
  radio: ['Space'],
  button: [],
  submit: [],
  reset: [],
  color: [],
  file: [],
};

function isEditableTarget(target, event) {
  if (!(target instanceof Element)) return false;
  if (target.closest(TEXT_TARGET)) return true;
  const input = target.closest('input');
  if (!input) return false;
  const keys = INPUT_KEYS[input.type];
  // A click or a wheel step over a field stays the field's.
  if (!keys || event.type !== 'keydown') return true;
  return keys.includes(event.code) && !(event.ctrlKey || event.metaKey || event.altKey);
}

// A modal dialog on top owns the keyboard: the page and the global actions
// behind its scrim stay inert. One that declares a data-shortcut-context runs
// that context's actions and its own Escape (`global.dismiss`) through the
// registry; one that declares none handles every key itself.
const DIALOG_CONTEXT = 'dialog';
const MODAL_DIALOG = '[role="dialog"][aria-modal="true"]';

// The layer that orders a dialog among the page's others: the z-index of its
// outermost positioned ancestor.
function stackingLayer(node) {
  let layer = 0;
  for (let element = node; element && element !== document.body; element = element.parentElement) {
    const style = getComputedStyle(element);
    if (style.position !== 'static' && style.zIndex !== 'auto') layer = Number(style.zIndex) || 0;
  }
  return layer;
}

// The visible element painted on top: the highest layer, document order
// breaking ties as painting does. One opened later under a higher one is not
// the top.
function topVisible(selector) {
  let top = null;
  let topLayer = -Infinity;
  for (const node of document.querySelectorAll(selector)) {
    if (!node.getClientRects().length || node.closest('[inert]')) continue;
    const layer = stackingLayer(node);
    if (layer >= topLayer) {
      top = node;
      topLayer = layer;
    }
  }
  return top;
}

export function topModalDialog() {
  return topVisible(MODAL_DIALOG);
}

// The top modal dialog owns the keyboard, else an element that declares a
// context via data-shortcut-context. `withOwnerSnapshot` resolves the owner
// once per synchronous operation instead of one query per guard.
let ownerSnapshot;

function keyboardOwner() {
  return topModalDialog() ?? topVisible('[data-shortcut-context]');
}

function withOwnerSnapshot(run) {
  const previous = ownerSnapshot;
  ownerSnapshot = keyboardOwner();
  try {
    return run();
  } finally {
    ownerSnapshot = previous;
  }
}

function contextOwner() {
  return ownerSnapshot !== undefined ? ownerSnapshot : keyboardOwner();
}

/// Guard for every `when` outside the modal: an element the modal does not
/// contain sits under its scrim. `offsetParent` cannot see it (a fixed overlay
/// leaves what it covers laid out), so layout alone keeps stale handlers live.
export function keyboardCaptured(element) {
  const owner = contextOwner();
  return Boolean(owner) && !owner.contains(element ?? null);
}

const ownerIsDialog = () => Boolean(contextOwner()?.matches(MODAL_DIALOG));

function actionContext() {
  const owner = contextOwner();
  if (owner) return owner.dataset.shortcutContext || DIALOG_CONTEXT;
  const active = document.querySelector('.content-section.active')?.id?.replace('section-', '') || 'home';
  if (active === 'home') return 'home';
  if (active === 'manual-edit-svelte') return 'develop';
  if (active === 'catalog') return 'cull';
  if (active === 'train') return 'train';
  return 'global';
}

function handlersFor(id) {
  return handlers.get(id) || [];
}

/// The newest handler that is both live (`when`) and `enabled`. Checking
/// `enabled` after picking would drop the key while an older enabled owner
/// is still mounted.
function activeHandler(id) {
  return [...handlersFor(id)].reverse().find((entry) => entry.when?.() !== false && entry.enabled?.() !== false) || null;
}

function shortcutFor(action) {
  return overrides[action.id] ?? action.defaultShortcut;
}

function eventShortcut(event) {
  // A lone Shift is a key of its own, for a hold (the brush's straight line);
  // the other modifiers only qualify a key.
  if (['ShiftLeft', 'ShiftRight'].includes(event.code) && !(event.ctrlKey || event.metaKey || event.altKey)) return 'Shift';
  const modifiers = [];
  if (event.ctrlKey || event.metaKey) modifiers.push('Ctrl');
  if (event.altKey) modifiers.push('Alt');
  if (event.shiftKey) modifiers.push('Shift');
  const code = event.type === 'wheel'
    ? event.deltaY < 0 ? 'WheelUp' : event.deltaY > 0 ? 'WheelDown' : null
    : event.type === 'pointerdown'
      ? event.button === 2 ? 'RightClick' : null
      : event.code || event.key;
  if (!code || ['ControlLeft', 'ControlRight', 'ShiftLeft', 'ShiftRight', 'AltLeft', 'AltRight', 'MetaLeft', 'MetaRight'].includes(code)) return null;
  return [...modifiers, code].join('+');
}

// Punctuation sits on other keys, or needs another Shift, outside the US
// layout: there the character typed names the shortcut.
const TYPED_KEYS = {
  '\\': ['Backslash'],
  '-': ['Minus'],
  '+': ['Shift+Equal', 'Equal'],
  '[': ['BracketLeft'],
  ']': ['BracketRight'],
  '/': ['Slash'],
  '?': ['Shift+Slash'],
};

function typedShortcut(shortcut, event) {
  const modifiers = `${event.ctrlKey || event.metaKey ? 'Ctrl+' : ''}${event.altKey ? 'Alt+' : ''}`;
  // On the key that carries the character in the US layout the code decides.
  return (TYPED_KEYS[event.key] ?? []).some((name) =>
    !(event.code && name.endsWith(event.code)) && shortcut === modifiers + name);
}

function equivalentShortcut(shortcut, event) {
  if (shortcut === eventShortcut(event)) return true;
  if (/^Numpad[0-9]$/.test(event.code || '') &&
      shortcut === eventShortcut({ ...event, code: event.code.replace('Numpad', 'Digit'),
        ctrlKey: event.ctrlKey, metaKey: event.metaKey, altKey: event.altKey, shiftKey: event.shiftKey })) return true;
  return typedShortcut(shortcut, event);
}

function answers(action, context, inDialog = false) {
  if (action.context === context) return true;
  if (action.context !== 'global' || context === DIALOG_CONTEXT) return false;
  return !inDialog || action.id === 'global.dismiss' || action.id === 'global.secondWindow';
}

function candidatesFor(shortcut, context, inDialog) {
  return ACTIONS.filter((action) => shortcutFor(action) === shortcut && answers(action, context, inDialog)).sort((left, right) => Number(right.context === context) - Number(left.context === context));
}

function runAction(action, phase, event) {
  if (action.kind === 'hold' && event?.type === 'wheel') return false;
  // Release goes to whoever took the press, not to whoever is active now: a
  // hold that outlives its owner's enablement must still be undone.
  if (action.kind === 'hold' && phase !== 'press') {
    const owner = held.get(action.id);
    if (!owner) return false;
    held.delete(action.id);
    owner.release?.(event);
    return true;
  }
  const handler = activeHandler(action.id);
  if (!handler) return false;
  if (action.kind === 'hold') {
    if (held.has(action.id)) return true;
    const result = handler.press?.(event);
    if (result === false) return false;
    held.set(action.id, handler);
    heldKeys.set(action.id, event?.code || event?.key);
    return true;
  }
  if (phase !== 'press' || (event?.repeat && !action.allowRepeat)) return false;
  return handler.run?.(event) !== false;
}

function onShortcutPress(event) {
  if (isEditableTarget(event.target, event)) return;
  const shortcut = eventShortcut(event);
  if (!shortcut) return;
  withOwnerSnapshot(() => {
    const context = actionContext();
    const inDialog = ownerIsDialog();
    // The context before global, then the brush in hand, then a key the user assigned before a default
    // one (an action added since can default to it), then the physical key before
    // the character.
    const assigned = (action) => Number(Object.hasOwn(overrides, action.id));
    const candidates = ACTIONS.filter((candidate) => answers(candidate, context, inDialog) && equivalentShortcut(shortcutFor(candidate), event))
      .sort((left, right) => Number(right.context === context) - Number(left.context === context)
        || Number(!!right.inHand) - Number(!!left.inHand)
        || assigned(right) - assigned(left)
        || Number(shortcutFor(right) === shortcut) - Number(shortcutFor(left) === shortcut));
    if (!candidates.some((action) => runAction(action, 'press', event))) return;
    event.preventDefault();
    event.stopPropagation();
  });
}

function onKeyUp(event) {
  withOwnerSnapshot(() => {
    // Precision modifiers may change while a key is held, and with them the
    // character it types: the physical key still owns its release.
    const action = ACTIONS.find((candidate) => held.has(candidate.id)
      && heldKeys.get(candidate.id) === (event.code || event.key));
    if (!action || !runAction(action, 'release', event)) return;
    event.preventDefault();
    event.stopPropagation();
  });
}

export function installShortcutDispatcher() {
  if (installed) return;
  installed = true;
  document.addEventListener('keydown', onShortcutPress, true);
  document.addEventListener('wheel', onShortcutPress, { capture: true, passive: false });
  document.addEventListener('pointerdown', onShortcutPress, true);
  document.addEventListener('keyup', onKeyUp, true);
  window.addEventListener('blur', releaseHeldShortcuts);
  window.addEventListener('redlnx:section-changed', publish);
}

export function registerShortcutHandler(id, handler) {
  if (!actionById.has(id)) throw new Error(`Unknown shortcut action: ${id}`);
  const entries = handlersFor(id);
  entries.push(handler);
  handlers.set(id, entries);
  publish();
  return () => {
    const next = handlersFor(id).filter((entry) => entry !== handler);
    if (next.length) handlers.set(id, next);
    else handlers.delete(id);
    if (held.get(id) === handler) {
      held.delete(id);
      handler.release?.();
    }
    publish();
  };
}

export function executeShortcutAction(id) {
  const action = actionById.get(id);
  return action && action.kind !== 'hold' ? withOwnerSnapshot(() => runAction(action, 'press')) : false;
}

/// Dispatch a keydown forwarded from an auxiliary window against the allowed
/// actions, honouring user overrides, presets, Numpad and active context.
export function dispatchForwardedShortcut(event, allowedIds) {
  const shortcut = eventShortcut(event);
  if (!shortcut) return false;
  return withOwnerSnapshot(() => {
    const context = actionContext();
    const inDialog = ownerIsDialog();
    const assigned = (action) => Number(Object.hasOwn(overrides, action.id));
    const candidates = ACTIONS.filter((candidate) =>
      allowedIds.has(candidate.id) &&
      candidate.kind !== 'hold' &&
      equivalentShortcut(shortcutFor(candidate), event) &&
      (candidate.id === 'global.secondWindow' || answers(candidate, context, inDialog)),
    ).sort(
      (left, right) =>
        Number(right.context === context) - Number(left.context === context) ||
        assigned(right) - assigned(left) ||
        Number(shortcutFor(right) === shortcut) - Number(shortcutFor(left) === shortcut),
    );
    return candidates.some((action) => runAction(action, 'press', event));
  });
}

export function releaseHeldShortcuts() {
  for (const [id, handler] of held) {
    held.delete(id);
    handler.release?.();
  }
}

export function getShortcutContext() {
  return actionContext();
}

export function listActions({ context = null, includeHidden = false } = {}) {
  return withOwnerSnapshot(() => {
    const wanted = context || actionContext();
    const inDialog = !context && ownerIsDialog();
    return ACTIONS.filter((action) => includeHidden || !action.hidden)
      .filter((action) => !context || action.context === context)
      .map((action) => {
        return {
          ...action,
          shortcut: shortcutFor(action),
          enabled: Boolean(activeHandler(action.id)),
          activeContext: answers(action, wanted, inDialog),
          rebound: Object.hasOwn(overrides, action.id),
        };
      });
  });
}

export function subscribeShortcuts(run) {
  subscribers.add(run);
  run(registryRevision);
  return () => subscribers.delete(run);
}

export function captureShortcut(event) {
  return eventShortcut(event);
}

// Two actions may share a key only if never live together. A `global` action
// is live in every context and collides with all; two different non-global
// contexts never collide.
function contextsCollide(one, other) {
  return one === other || one === 'global' || other === 'global';
}

/// Assignments that must be refused: the two actions answer the same key in
/// the same moment, and the sort in `onKeyDown` would silently pick one.
export function shortcutConflicts(id, shortcut) {
  const action = actionById.get(id);
  if (!action || !shortcut) return [];
  return ACTIONS.filter((candidate) => candidate.id !== id && !candidate.inHand === !action.inHand
    && contextsCollide(candidate.context, action.context) && shortcutFor(candidate) === shortcut)
    .map((candidate) => candidate.id);
}

/// Legal shared keys across contexts never active together: reported, never
/// blocked.
export function shortcutOverlaps(id, shortcut) {
  const action = actionById.get(id);
  if (!action || !shortcut) return [];
  return ACTIONS.filter((candidate) => candidate.id !== id && !contextsCollide(candidate.context, action.context) && shortcutFor(candidate) === shortcut)
    .map((candidate) => candidate.id);
}

export function setShortcutOverride(id, shortcut) {
  if (!actionById.has(id) || typeof shortcut !== 'string' || !shortcut) return false;
  // A wheel step or a click has no release to end a hold.
  if (actionById.get(id).kind === 'hold' && /(?:^|\+)(?:Wheel(?:Up|Down)|RightClick)$/.test(shortcut)) return false;
  if (shortcutConflicts(id, shortcut).length) return false;
  overrides = { ...overrides, [id]: shortcut };
  persist();
  releaseHeldShortcuts();
  publish();
  return true;
}

export function resetShortcutOverride(id) {
  const action = actionById.get(id);
  if (!action || shortcutConflicts(id, action.defaultShortcut).length) return false;
  const { [id]: _, ...rest } = overrides;
  overrides = rest;
  persist();
  releaseHeldShortcuts();
  publish();
  return true;
}

const SHORTCUT_PRESETS = [
  {
    id: 'redlnx',
    labelKey: 'settings.shortcutsPresetRedlnx',
    overrides: {},
  },
  {
    id: 'lightroom',
    labelKey: 'settings.shortcutsPresetLightroom',
    overrides: {
      'global.import': 'Ctrl+Shift+KeyI',
      'cull.copySettings': 'Ctrl+Shift+KeyC',
      'cull.pasteSettings': 'Ctrl+Shift+KeyV',
      'develop.copySettings': 'Ctrl+Shift+KeyC',
      'develop.pasteSettings': 'Ctrl+Shift+KeyV',
      'develop.export': 'Ctrl+Shift+KeyE',
      'develop.wbEyedropper': 'KeyW',
      'develop.holdWhites': '',
      'develop.autoDevelop': 'Ctrl+KeyU',
      'develop.newVariant': 'Ctrl+Quote',
      'develop.resetPhoto': 'Ctrl+Shift+KeyR',
      'develop.photoInfo': 'KeyI',
      'develop.holdTint': '',
      'develop.saveXmp': 'Ctrl+KeyS',
      'develop.brushStraight': 'Shift',
      'develop.brushResize': '',
    },
  },
  {
    id: 'captureone',
    labelKey: 'settings.shortcutsPresetCaptureOne',
    overrides: {
      'global.import': 'Ctrl+Shift+KeyI',
      'cull.copySettings': 'Ctrl+Shift+KeyC',
      'cull.pasteSettings': 'Ctrl+Shift+KeyV',
      'develop.copySettings': 'Ctrl+Shift+KeyC',
      'develop.pasteSettings': 'Ctrl+Shift+KeyV',
      'develop.export': 'Ctrl+Shift+KeyD',
      'develop.wbEyedropper': 'KeyW',
      'develop.holdWhites': '',
      'develop.cropTool': 'KeyC',
      'develop.holdContrast': '',
      'develop.beforeAfter': 'KeyY',
      'develop.compareCycle': 'Shift+KeyY',
      'develop.autoDevelop': 'Ctrl+KeyL',
      'develop.resetPhoto': 'Ctrl+KeyR',
      'develop.newVariant': 'F2',
      'develop.brushStraight': 'Shift',
      'develop.brushResize': '',
    },
  },
];

export function listShortcutPresets() {
  return SHORTCUT_PRESETS.map(({ id, labelKey }) => ({ id, labelKey }));
}

export function activeShortcutPreset() {
  for (const preset of SHORTCUT_PRESETS) {
    const matches = ACTIONS.every((action) => {
      const current = shortcutFor(action) || '';
      const target = (Object.hasOwn(preset.overrides, action.id) ? preset.overrides[action.id] : action.defaultShortcut) || '';
      return current === target;
    });
    if (matches) return preset.id;
  }
  return 'custom';
}

export function applyShortcutPreset(id) {
  const preset = SHORTCUT_PRESETS.find((entry) => entry.id === id);
  if (!preset) return false;
  overrides = { ...preset.overrides };
  persist();
  releaseHeldShortcuts();
  publish();
  return true;
}

export function resetAllShortcutOverrides() {
  overrides = {};
  persist();
  releaseHeldShortcuts();
  publish();
}

// Ctrl and Cmd are one modifier here; each system knows it by its own key.
const CTRL_LABEL = IS_MAC ? '⌘' : 'Ctrl';

export function formatShortcut(shortcut) {
  if (!shortcut) return '';
  const labels = {
    Ctrl: CTRL_LABEL,
    ArrowLeft: '←',
    ArrowRight: '→',
    ArrowUp: '↑',
    ArrowDown: '↓',
    Backslash: '\\',
    BracketLeft: '[',
    BracketRight: ']',
    Equal: '=',
    Escape: 'Esc',
    Quote: "'",
    KeyK: 'K',
    KeyO: 'O',
    KeyP: 'P',
    KeyX: 'X',
    KeyZ: 'Z',
    KeyC: 'C',
    KeyD: 'D',
    KeyE: 'E',
    KeyI: 'I',
    KeyV: 'V',
    Minus: '−',
    Shift: 'Shift',
    Slash: '/',
    Space: 'Space',
    WheelUp: 'Wheel up',
    WheelDown: 'Wheel down',
    RightClick: 'Right click',
  };
  if (shortcut === 'Shift+Slash') return '?';
  if (shortcut === 'Shift+Equal') return '+';
  return shortcut.split('+').map((part) => labels[part] || part.replace(/^Digit/, '').replace(/^Key/, '')).join(' + ');
}

export function fuzzyScore(query, text) {
  const needle = String(query || '').trim().toLocaleLowerCase();
  const haystack = String(text || '').toLocaleLowerCase();
  if (!needle) return 0;
  const direct = haystack.indexOf(needle);
  if (direct >= 0) return direct;
  let score = 0;
  let cursor = 0;
  for (const char of needle) {
    const found = haystack.indexOf(char, cursor);
    if (found < 0) return Number.POSITIVE_INFINITY;
    score += found - cursor;
    cursor = found + 1;
  }
  return score + haystack.length;
}

// context defaults to the live one; the settings map asks about a context it
// is not in, which is exactly the case the live-only reading cannot answer.
export function actionsForShortcut(shortcut, context) {
  return candidatesFor(shortcut, context ?? actionContext(), context == null && ownerIsDialog()).map((action) => action.id);
}
