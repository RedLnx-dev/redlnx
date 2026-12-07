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

// Open state, size and dock of the develop filmstrip tray: geometry and its
// persistence, nothing that depends on what the strip shows. Its effects are
// registered by the component that calls `createTrayLayout` while it mounts.

import { untrack } from 'svelte';
import {
  beginTrayDockDrag,
  endTrayDockDrag,
  isSideDock,
  setTrayDock,
  setTraySize,
  traySize,
  trayDock,
  updateTrayDockDrag,
} from './tray-dock.svelte.js';

const OPEN_KEY = 'redlnx.manualEdit.selectionTray.open';
const HEIGHT_KEY = 'redlnx.manualEdit.selectionTray.height';

function readOpen() {
  try {
    return localStorage.getItem(OPEN_KEY) === '1';
  } catch (_) {
    return false;
  }
}

// The bottom dock keeps the historical key so an existing height survives the
// upgrade; the side docks keep their own width under the dock store.
function readHeight() {
  const stored = traySize('bottom');
  if (stored) return stored;
  try {
    const value = Number(localStorage.getItem(HEIGHT_KEY));
    return Number.isFinite(value) && value > 0 ? value : null;
  } catch (_) {
    return null;
  }
}

/// `element` reads the tray's root element.
export function createTrayLayout({ element, onsettle, onresizeend }) {
  const layout = $state({ open: readOpen(), height: readHeight(), limits: { minimum: 88, maximum: 400 } });
  const side = () => isSideDock(trayDock.position);

  function space(name, fallback) {
    const tray = element();
    if (!tray) return fallback;
    // A custom property comes back as written: the spacing scale is in rem,
    // and the callers want pixels.
    const raw = getComputedStyle(tray).getPropertyValue(name).trim();
    const value = Number.parseFloat(raw);
    if (!value) return fallback;
    return raw.endsWith('rem')
      ? value * Number.parseFloat(getComputedStyle(document.documentElement).fontSize)
      : value;
  }

  // Cached, not measured per drag frame; the observer below tracks changes.
  function measureLimits() {
    const minimum = Math.round(space('--space-xl', 35) * 2.5);
    const parent = element()?.parentElement;
    const available = side()
      ? parent?.clientWidth || window.innerWidth
      : parent?.clientHeight || window.innerHeight;
    layout.limits = { minimum, maximum: Math.max(minimum, Math.round(available * 0.45)) };
  }

  function applyHeight(value) {
    layout.height = Math.round(Math.max(layout.limits.minimum, Math.min(layout.limits.maximum, value)));
  }

  function saveHeight() {
    if (!layout.height) return;
    setTraySize(layout.height);
    if (trayDock.position !== 'bottom') return;
    try {
      localStorage.setItem(HEIGHT_KEY, String(layout.height));
    } catch (_) {
      return;
    }
  }

  $effect(() => {
    const parent = element()?.parentElement;
    if (!parent) return;
    const sizeObserver = new ResizeObserver(() => {
      measureLimits();
      if (layout.height) applyHeight(layout.height);
    });
    sizeObserver.observe(parent);
    return () => sizeObserver.disconnect();
  });

  // Re-docking swaps which measurement bounds the tray without the area around
  // it changing size, so the observer above never hears about it.
  $effect(() => {
    void trayDock.position;
    if (element()) untrack(measureLimits);
  });

  return {
    layout,
    space,

    // atoms/ColumnResizeHandle, told the growth direction (a right dock widens
    // leftward) and the drag start, so the native preview stops animating.
    commitHeight(value) {
      layout.height = value;
      saveHeight();
      onresizeend?.();
      onsettle?.();
    },

    // Show molecules/TrayDropZones.svelte and dock into the zone under the
    // pointer; outside every zone nothing changes.
    beginDock(event) {
      beginTrayDockDrag();
      event.currentTarget.setPointerCapture?.(event.pointerId);
      event.preventDefault();
    },

    moveDock(event) {
      if (!trayDock.dragging) return;
      updateTrayDockDrag(
        event.clientX,
        event.clientY,
        element()?.parentElement?.getBoundingClientRect(),
      );
    },

    endDock(event) {
      if (!trayDock.dragging) return;
      if (event?.pointerId != null && event.currentTarget.hasPointerCapture?.(event.pointerId)) {
        event.currentTarget.releasePointerCapture(event.pointerId);
      }
      if (endTrayDockDrag()) layout.height = traySize();
      onsettle?.();
    },

    dockKey(event) {
      const order = ['left', 'bottom', 'right'];
      const at = order.indexOf(trayDock.position);
      const next = event.key === 'ArrowLeft' ? at - 1 : event.key === 'ArrowRight' ? at + 1 : -1;
      if (next < 0 || next >= order.length) return;
      event.preventDefault();
      setTrayDock(order[next]);
      layout.height = traySize();
      onsettle?.();
    },

    toggle() {
      layout.open = !layout.open;
      try {
        localStorage.setItem(OPEN_KEY, layout.open ? '1' : '0');
      } catch (_) {
        return;
      }
    },

    settle(event) {
      if (event.propertyName === (side() ? 'width' : 'height')) onsettle?.();
    },
  };
}
