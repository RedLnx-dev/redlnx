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

import { displaySize } from '../../features/manual-edit/display-size.js';

const RATIOS = {
  Square: 1,
  Ratio3x4: 3 / 4,
  Ratio4x3: 4 / 3,
  Ratio4x5: 4 / 5,
  Ratio5x4: 5 / 4,
  Ratio5x7: 5 / 7,
  Ratio7x5: 7 / 5,
  Ratio2x3: 2 / 3,
  Ratio3x2: 3 / 2,
  Ratio16x9: 16 / 9,
  Ratio9x16: 9 / 16,
  Ratio21x9: 21 / 9,
};

export function ratioFor(value, photoW, photoH) {
  if (value === 'Original') {
    const w = Number(photoW);
    const h = Number(photoH);
    return w > 0 && h > 0 ? w / h : null;
  }
  return RATIOS[value] ?? null;
}

export function orientedPhotoSize(state) {
  return displaySize(state);
}

export function currentCropRatio(state) {
  const { width, height } = orientedPhotoSize(state);
  const crop = state?.adjustments?.transform?.crop;
  if (!crop?.enabled) return width / height;
  const w = (crop.right ?? 1) - (crop.left ?? 0);
  const h = (crop.bottom ?? 1) - (crop.top ?? 0);
  return w > 0 && h > 0 ? (width * w) / (height * h) : width / height;
}
