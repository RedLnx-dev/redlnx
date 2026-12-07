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

export const HISTOGRAM_REGIONS = Object.freeze([
  Object.freeze({ field: 'blacks', min: -100, max: 100, step: 1 }),
  Object.freeze({ field: 'shadows', min: -100, max: 100, step: 1 }),
  Object.freeze({ field: 'exposure', min: -5, max: 5, step: 0.01 }),
  Object.freeze({ field: 'highlights', min: -100, max: 100, step: 1 }),
  Object.freeze({ field: 'whites', min: -100, max: 100, step: 1 }),
]);

export function histogramRegion(unitX) {
  const index = Math.min(HISTOGRAM_REGIONS.length - 1, Math.max(0, Math.floor(unitX * 5)));
  return HISTOGRAM_REGIONS[index];
}

export function histogramDragValue(region, initial, deltaX, width, precise = false) {
  const span = region.max - region.min;
  const precision = precise ? 0.2 : 1;
  const raw = initial + (deltaX / Math.max(1, width)) * span * precision;
  const snapped = Math.round(raw / region.step) * region.step;
  return Math.min(region.max, Math.max(region.min, snapped));
}

export function histogramKeyValue(region, current, key, precise = false) {
  const direction = key === 'ArrowRight' || key === 'ArrowUp' ? 1
    : key === 'ArrowLeft' || key === 'ArrowDown' ? -1 : 0;
  if (!direction) return current;
  const scale = precise ? 0.2 : 1;
  const next = current + direction * region.step * scale;
  return Math.min(region.max, Math.max(region.min, next));
}
