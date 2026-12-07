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

import { sampleNativeWbRoi } from '../../features/manual-edit/api.js';
import { meanPreviewRgb } from './preview-geometry.js';

const ROI = 15;

// What the user saw under the pointer: the presented frame when the native
// presenter shows the photo, else the preview image.
export async function displayedColor(point, path) {
  try {
    if (document.body.classList.contains('native-preview-presented')) {
      const roi = await sampleNativeWbRoi(point.x, point.y, path);
      return roi?.rgba?.length === ROI * ROI * 4 ? meanPreviewRgb(roi.rgba, ROI, 5, 5) : null;
    }
    const image = document.getElementById('me-svelte-preview-image');
    if (!image?.naturalWidth || !image.naturalHeight) return null;
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 1;
    const context = canvas.getContext('2d', { willReadFrequently: true });
    const x = Math.round(point.x * (image.naturalWidth - 1));
    const y = Math.round(point.y * (image.naturalHeight - 1));
    context.drawImage(image, x, y, 1, 1, 0, 0, 1, 1);
    return Array.from(context.getImageData(0, 0, 1, 1).data.slice(0, 3));
  } catch {
    return null;
  }
}
