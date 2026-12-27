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

// What the shortcuts do, by area, for the panel that shows them. A row is one
// action, or the few that are one gesture ("Brush size" on two keys): those read
// as one row under `rows.<label>` and are rebound one by one.
import { fuzzyScore, formatShortcut } from './shortcut-bridge.js';

const together = (label, ...ids) => ({ label, ids });
const stars = (context) => together('stars', ...[1, 2, 3, 4, 5].map((count) => `${context}.rating${count}`));
const colors = (context) => together('colors', ...['Red', 'Yellow', 'Green', 'Blue'].map((color) => `${context}.color${color}`));
const rating = (context) => ({
  id: 'rating',
  icon: 'star',
  rows: [stars(context), `${context}.rating0`, colors(context), `${context}.pick`, `${context}.reject`, `${context}.unflag`],
});

const AREAS = {
  global: [
    { id: 'goTo', icon: 'arrowRight', rows: ['global.search', 'global.home', 'global.train', 'global.styles', 'global.batch', 'global.settings'] },
    { id: 'app', icon: 'monitor', rows: ['global.palette', 'global.overlay', 'global.secondWindow', 'global.print', 'global.import', 'global.selectFolders'] },
    { id: 'home', icon: 'workspace', rows: ['home.resumeDevelop'] },
    { id: 'train', icon: 'learn', rows: ['train.undo'] },
  ],
  cull: [
    rating('cull'),
    { id: 'photos', icon: 'photo', rows: [together('previousNext', 'cull.previous', 'cull.next'), 'cull.selectAll', 'cull.develop', 'cull.editExternal', 'cull.rename', 'cull.targetCollection'] },
    { id: 'edit', icon: 'sliders', rows: ['cull.copySettings', 'cull.pasteSettings'] },
    { id: 'view', icon: 'eye', rows: [together('gridSize', 'cull.zoomOut', 'cull.zoomIn'), 'cull.viewerInfo'] },
  ],
  develop: [
    { id: 'hold', icon: 'contrast', rows: ['Exposure', 'Contrast', 'Highlights', 'Shadows', 'Whites', 'Blacks', 'Tint', 'Saturation', 'Vibrance'].map((name) => `develop.hold${name}`) },
    { id: 'edit', icon: 'sliders', rows: ['develop.autoDevelop', 'develop.wbEyedropper', 'develop.filmNegative', 'develop.undo', 'develop.redo', 'develop.copySettings', 'develop.pasteSettings', 'develop.pasteDirect', 'develop.resetPhoto', 'develop.resetXmp', 'develop.saveXmp'] },
    { id: 'view', icon: 'eye', rows: ['develop.beforeAfter', 'develop.compareCycle', 'develop.referenceView', 'develop.temporaryZoom', 'develop.clipping', 'develop.softProof', 'develop.photoInfo'] },
    rating('develop'),
    { id: 'brush', icon: 'brush', rows: [together('brushSize', 'develop.brushSmaller', 'develop.brushLarger'), together('brushFeather', 'develop.brushHarder', 'develop.brushSofter'), 'develop.brushResize', 'develop.brushStraight'] },
    { id: 'masks', icon: 'layers', rows: ['develop.maskAdd', 'develop.maskSubtract', 'develop.maskIntersect'] },
    { id: 'crop', icon: 'crop', rows: ['develop.cropTool', 'develop.cropConfirm', 'develop.cropLockRatio', 'develop.cropGuide', 'develop.autoStraighten'] },
    { id: 'photos', icon: 'photo', rows: [together('previousNext', 'develop.previous', 'develop.next'), 'develop.selectAll', 'develop.newVariant', together('copies', 'develop.previousCopy', 'develop.nextCopy'), 'develop.editExternal', 'develop.export'] },
  ],
};

/// The tabs of the panel, each with the registry contexts it covers.
export const SHORTCUT_SCOPES = [
  { id: 'global', contexts: ['global', 'home', 'train'] },
  { id: 'cull', contexts: ['cull'] },
  { id: 'develop', contexts: ['develop'] },
];

export const scopeOf = (context) => SHORTCUT_SCOPES.find((scope) => scope.contexts.includes(context))?.id ?? 'global';

/// The areas of `scopeId` over `actions`, their rows as `{ label, actions }`
/// (`label` null for a single action). An action no area names comes last, on its
/// own, so a new one is never missing.
export function shortcutAreas(scopeId, actions) {
  const { contexts } = SHORTCUT_SCOPES.find((scope) => scope.id === scopeId);
  const left = new Map(actions.filter((action) => contexts.includes(action.context)).map((action) => [action.id, action]));
  const take = (ids) => ids.flatMap((id) => {
    const action = left.get(id);
    left.delete(id);
    return action ? [action] : [];
  });
  const areas = AREAS[scopeId].map(({ id, icon, rows }) => ({
    id,
    icon,
    rows: rows.map((row) => (typeof row === 'string' ? { label: null, actions: take([row]) } : { label: row.label, actions: take(row.ids) }))
      .filter((row) => row.actions.length),
  }));
  const others = [...left.values()].map((action) => ({ label: null, actions: [action] }));
  return [...areas, { id: 'other', icon: 'keyboard', rows: others }].filter((area) => area.rows.length);
}

/// `areas` with only the rows `query` finds, by name or key.
export function findShortcuts(areas, query, t) {
  if (!query) return areas;
  const found = (row) => row.actions.some((action) =>
    Number.isFinite(fuzzyScore(query, `${row.label ? t(`shortcuts.rows.${row.label}`) : ''} ${t(action.labelKey)} ${formatShortcut(action.shortcut)}`)));
  return areas.map((area) => ({ ...area, rows: area.rows.filter(found) })).filter((area) => area.rows.length);
}

const MAC = formatShortcut('Ctrl') !== 'Ctrl';
const DRAWN = { Shift: 'shift', Enter: 'enter', ...(MAC ? { Alt: 'option' } : {}) };

/// The keys of `shortcut` as they are drawn, one entry each: `{ name }`, with the
/// `icon` of those that have a sign of their own.
export function keysOf(shortcut) {
  const whole = formatShortcut(shortcut);
  const parts = whole.includes(' + ') ? shortcut.split('+') : [shortcut];
  return parts.map((part) => ({ name: parts.length > 1 ? formatShortcut(part) : whole, icon: DRAWN[part] }));
}

/// The key caps of a row: each shortcut's keys, a run of digits as its two ends.
export function capsOf(actions) {
  const shortcuts = actions.map((action) => action.shortcut).filter(Boolean);
  const digits = shortcuts.map((shortcut) => Number(shortcut.match(/^Digit(\d)$/)?.[1] ?? NaN));
  const run = digits.length > 2 && digits.every((digit, index) => index === 0 ? digit >= 0 : digit === digits[index - 1] + 1);
  return run ? [[{ name: `${digits[0]} – ${digits.at(-1)}` }]] : shortcuts.map(keysOf);
}
