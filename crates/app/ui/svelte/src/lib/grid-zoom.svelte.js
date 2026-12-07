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

const WHEEL_ZOOM_INTERVAL_MS = 90;

export function createZoomScale({ levels, storageKey, defaultIndex, migrate }) {
  const clamp = (index) => Math.min(Math.max(index, 0), levels.length - 1);
  const initial = () => {
    const raw = Number.parseInt(localStorage.getItem(storageKey) ?? '', 10);
    if (!Number.isInteger(raw)) return clamp(defaultIndex);
    return clamp(migrate ? migrate(raw) : raw);
  };
  const scale = $state({ index: initial() });
  const canZoom = (delta) => {
    const next = scale.index + delta;
    return next >= 0 && next < levels.length;
  };
  return {
    canZoom,
    index: () => scale.index,
    value: () => levels[scale.index],
    zoomBy: (delta) => {
      if (!canZoom(delta)) return;
      scale.index += delta;
      localStorage.setItem(storageKey, String(scale.index));
    },
  };
}

export function createZoomWheel(zoomBy, intervalMs = WHEEL_ZOOM_INTERVAL_MS) {
  let lastZoomAt = 0;
  return (event) => {
    if ((!event.ctrlKey && !event.metaKey) || event.deltaY === 0) return;
    event.preventDefault();
    const now = performance.now();
    if (now - lastZoomAt < intervalMs) return;
    lastZoomAt = now;
    zoomBy(event.deltaY < 0 ? 1 : -1);
  };
}
