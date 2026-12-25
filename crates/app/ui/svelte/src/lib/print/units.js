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

// Lengths of a print sheet: every one is kept in millimetres and shown in the
// unit the photographer reads.

const MM_PER_INCH = 25.4;
export const POINT_MM = MM_PER_INCH / 72;

export const UNITS = Object.freeze({
  mm: { mm: 1, step: 1, digits: 1 },
  cm: { mm: 10, step: 0.1, digits: 2 },
  in: { mm: MM_PER_INCH, step: 0.05, digits: 2 },
  pt: { mm: POINT_MM, step: 1, digits: 0 },
});

export const toUnit = (mm, unit) => Number((mm / UNITS[unit].mm).toFixed(UNITS[unit].digits));
export const fromUnit = (value, unit) => value * UNITS[unit].mm;
/// Finer than the unit reads: a page is measured in the millimetres of its file.
export const roundMm = (mm) => Math.round(mm * 100) / 100;

export const formatSize = (width, height, unit) => `${toUnit(width, unit)} x ${toUnit(height, unit)} ${unit}`;

/// Papers by their short and long side; `custom` carries its own.
export const PAPERS = Object.freeze({
  a5: [148, 210],
  a4: [210, 297],
  a3: [297, 420],
  a2: [420, 594],
  letter: [215.9, 279.4],
  '10x15': [100, 150],
  '13x18': [130, 180],
  '15x20': [150, 200],
  '20x20': [200, 200],
  '20x30': [200, 300],
  '13x19in': [330.2, 482.6],
  '24x36in': [609.6, 914.4],
});

/// The prints a package is made of, by their short and long side.
export const PRINT_SIZES = Object.freeze([
  [35, 45],
  [50, 50],
  [50, 75],
  [65, 90],
  [90, 130],
  [100, 150],
  [130, 180],
  [150, 200],
  [200, 300],
]);

export const pixelsToDpi = (pixels, mm) => (pixels / mm) * MM_PER_INCH;
export const mmToPixels = (mm, dpi) => (mm / MM_PER_INCH) * dpi;
