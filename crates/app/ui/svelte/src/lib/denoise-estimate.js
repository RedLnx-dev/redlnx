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

import { t } from './i18n.js';

// After this many computed photos the average is stable: the label drops
// the approximation and shows minutes and seconds.
export const EXACT_AFTER_PHOTOS = 10;

export function denoiseTimeLabel(photos, averageMillis, measuredPhotos = 0) {
  if (!photos) return t('manualEdit.denoiseBatch.complete');
  if (!Number.isFinite(averageMillis) || averageMillis <= 0) {
    return t('manualEdit.denoiseBatch.calculating');
  }
  const seconds = Math.ceil(photos * averageMillis / 1000);
  if (measuredPhotos >= EXACT_AFTER_PHOTOS) {
    const minutes = Math.floor(seconds / 60);
    if (!minutes) return t('manualEdit.denoiseBatch.exactSeconds', { seconds });
    return t('manualEdit.denoiseBatch.exact', { minutes, seconds: seconds % 60 });
  }
  if (seconds < 90) return t('manualEdit.denoiseBatch.seconds', { count: seconds });
  const minutes = Math.ceil(seconds / 60);
  return t('manualEdit.denoiseBatch.minutes', { count: minutes });
}
