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

// Develop tray dock (bottom, left, right; no floating window) and its size,
// remembered per dock: a height at the bottom, a width at the sides.

const DOCK_KEY = 'redlnx.manualEdit.selectionTray.dock';
const SIZE_KEY = 'redlnx.manualEdit.selectionTray.size';
const DOCKS = ['bottom', 'left', 'right'];

function readDock() {
  try {
    const stored = localStorage.getItem(DOCK_KEY);
    return DOCKS.includes(stored) ? stored : 'bottom';
  } catch (_) {
    return 'bottom';
  }
}

function readSizes() {
  try {
    const parsed = JSON.parse(localStorage.getItem(SIZE_KEY) ?? 'null');
    return parsed && typeof parsed === 'object' ? parsed : {};
  } catch (_) {
    return {};
  }
}

export const trayDock = $state({
  position: readDock(),
  sizes: readSizes(),
  dragging: false,
  target: null,
});

export function isSideDock(position = trayDock.position) {
  return position === 'left' || position === 'right';
}

export function setTrayDock(position) {
  if (!DOCKS.includes(position) || position === trayDock.position) return;
  trayDock.position = position;
  try {
    localStorage.setItem(DOCK_KEY, position);
  } catch (_) {
    /* private mode: the session still honours the choice */
  }
}

export function traySize(position = trayDock.position) {
  const value = Number(trayDock.sizes[position]);
  return Number.isFinite(value) && value > 0 ? value : null;
}

export function setTraySize(value, position = trayDock.position) {
  trayDock.sizes = { ...trayDock.sizes, [position]: value };
  try {
    localStorage.setItem(SIZE_KEY, JSON.stringify(trayDock.sizes));
  } catch (_) {
    /* as above */
  }
}

/// Drop zones as fractions of the tray area, exported so the overlay draws the
/// rectangles `dockForPointer` tests.
export const DOCK_ZONES = Object.freeze({ side: 0.28, bottom: 0.26 });

/// Dock under the pointer at `(x, y)`; `null` = no zone, dropping changes
/// nothing. The bottom band wins the corners.
export function dockForPointer(x, y, rect) {
  if (!rect || rect.width <= 0 || rect.height <= 0) return null;
  const relativeX = (x - rect.left) / rect.width;
  const relativeY = (y - rect.top) / rect.height;
  if (relativeX < 0 || relativeX > 1 || relativeY < 0 || relativeY > 1) return null;
  if (relativeY > 1 - DOCK_ZONES.bottom) return 'bottom';
  if (relativeX < DOCK_ZONES.side) return 'left';
  if (relativeX > 1 - DOCK_ZONES.side) return 'right';
  return null;
}

export function beginTrayDockDrag() {
  trayDock.dragging = true;
  trayDock.target = null;
}

export function updateTrayDockDrag(x, y, rect) {
  if (!trayDock.dragging) return;
  trayDock.target = dockForPointer(x, y, rect);
}

/// Commit the drag. Returns true when the tray actually moved, so the caller can
/// re-read the size the new dock remembers.
export function endTrayDockDrag() {
  const target = trayDock.target;
  trayDock.dragging = false;
  trayDock.target = null;
  if (!target || target === trayDock.position) return false;
  setTrayDock(target);
  return true;
}
