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

const PREFIX = 'redlnx.manualEdit.sidebar';
const RAIL_MODES = new Set(['edit', 'masks', 'retouch', 'geometry']);

export const SIDEBAR_SPECS = Object.freeze({
  left: Object.freeze({ defaultWidth: 300, minWidth: 260, maxWidth: 480 }),
  right: Object.freeze({ defaultWidth: 384, minWidth: 320, maxWidth: 520 }),
});

function read(key) {
  try {
    return localStorage.getItem(`${PREFIX}.${key}`);
  } catch (_) {
    return null;
  }
}

function write(key, value) {
  try {
    localStorage.setItem(`${PREFIX}.${key}`, value);
  } catch (_) {
    return;
  }
}

// Sections that were split: a stored id opens every section it became.
const SPLIT_SECTIONS = Object.freeze({ scopes: ['histogram', 'video-scopes'] });

function readOpenKey(key, allowed, fallback) {
  try {
    const value = JSON.parse(read(key) ?? 'null');
    if (Array.isArray(value)) {
      const ids = value.flatMap((id) => SPLIT_SECTIONS[id] ?? [id]);
      return [...new Set(ids)].filter((id) => allowed.includes(id));
    }
  } catch (_) {
    return [...fallback];
  }
  return [...fallback];
}

export function constrainSidebarWidth(side, width) {
  const spec = SIDEBAR_SPECS[side];
  if (width === null || width === undefined || width === '') return spec?.defaultWidth ?? 0;
  const value = Number(width);
  if (!spec || !Number.isFinite(value)) return spec?.defaultWidth ?? 0;
  return Math.round(Math.max(spec.minWidth, Math.min(spec.maxWidth, value)));
}

export function loadSidebarSettings(leftSections, rightSections) {
  return {
    leftWidth: constrainSidebarWidth('left', read('left.width')),
    rightWidth: constrainSidebarWidth('right', read('right.width')),
    leftCollapsed: read('left.collapsed') === '1',
    rightCollapsed: read('right.collapsed') === '1',
    leftOpen: readOpenKey('left.open', leftSections, [leftSections[0]]),
    rightOpen: readOpenKey('right.open', rightSections, ['basic']),
  };
}

export function saveSidebarWidth(side, width) {
  write(`${side}.width`, String(constrainSidebarWidth(side, width)));
}

export function saveSidebarCollapsed(side, collapsed) {
  write(`${side}.collapsed`, collapsed ? '1' : '0');
}

export function saveSidebarOpen(side, open) {
  write(`${side}.open`, JSON.stringify(open));
}

export function saveLastOpen(side, open) {
  write(`${side}.lastOpen`, JSON.stringify(open));
}

export function loadLastOpen(side, allowed, fallback) {
  return readOpenKey(`${side}.lastOpen`, allowed, fallback);
}

export function loadHiddenSections(allowed) {
  return readOpenKey('hidden', allowed, []);
}

export function saveHiddenSections(hidden) {
  write('hidden', JSON.stringify(hidden));
}

// Which rail holds each section, in order. Every known section appears exactly
// once: stored unknown ids are dropped, and a section the stored layout does
// not mention (new, or split) joins its default rail at its default position.
export function loadSectionLayout(defaults) {
  let stored = null;
  try {
    stored = JSON.parse(read('layout') ?? 'null');
  } catch (_) {
    stored = null;
  }
  const known = new Set([...defaults.left, ...defaults.right]);
  const seen = new Set();
  const take = (ids) =>
    (Array.isArray(ids) ? ids : [])
      .flatMap((id) => SPLIT_SECTIONS[id] ?? [id])
      .filter((id) => known.has(id) && !seen.has(id) && seen.add(id));
  const layout = { left: take(stored?.left), right: take(stored?.right) };
  for (const side of ['left', 'right']) {
    defaults[side].forEach((id, index) => {
      if (seen.has(id)) return;
      seen.add(id);
      const next = defaults[side].slice(index + 1).find((later) => layout[side].includes(later));
      const at = next ? layout[side].indexOf(next) : layout[side].length;
      layout[side] = [...layout[side].slice(0, at), id, ...layout[side].slice(at)];
    });
  }
  return layout;
}

export function saveSectionLayout(layout) {
  write('layout', JSON.stringify(layout));
}

/** New layout with `key` moved into `side`, before `beforeKey` (or last). */
export function moveSection(layout, key, side, beforeKey = null) {
  const without = {
    left: layout.left.filter((id) => id !== key),
    right: layout.right.filter((id) => id !== key),
  };
  const target = without[side];
  const at = beforeKey && target.includes(beforeKey) ? target.indexOf(beforeKey) : target.length;
  return { ...without, [side]: [...target.slice(0, at), key, ...target.slice(at)] };
}

export function loadRailMode() {
  const mode = read('right.mode');
  return RAIL_MODES.has(mode) ? mode : 'edit';
}

export function saveRailMode(mode) {
  if (RAIL_MODES.has(mode)) write('right.mode', mode);
}

export function toggleSidebarSection(open, id, nextOpen) {
  if (nextOpen) return open.includes(id) ? open : [...open, id];
  return open.filter((key) => key !== id);
}
