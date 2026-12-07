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

// "Match colour" in the reference view: the open photo takes the colour of the
// reference. The backend stores the look as an imported film; applying it here
// is an ordinary film change, so undo and Intensity are the develop's own.

import { t } from './i18n.js';
import { manualEdit } from './store-bridge.js';
import { referenceColourMatch, setActiveLookPack } from '../../features/manual-edit/api.js';
import { showToast } from '../../shared/toast.js';
import { userMessage } from '../../shared/user-error.js';

/// Keys of the looks a match stores (`store_own_cube`, stem "Match <name>").
export const MATCH_LOOK_PREFIX = 'imported-luts/match-';

export function createReferenceMatch() {
  const match = $state({ busy: false });

  async function run() {
    const session = manualEdit.getState();
    const reference = session.referencePhoto?.path;
    const photoPath = session.photoPath;
    if (!reference || !photoPath || !session.adjustments || match.busy) return;
    match.busy = true;
    try {
      const result = await referenceColourMatch(photoPath, session.adjustments, reference);
      if (manualEdit.getState().photoPath !== photoPath) return;
      if (result.kind === 'tooDifferent') {
        showToast(t('manualEdit.chrome.colourMatchTooDifferent'), 'info');
        return;
      }
      await setActiveLookPack(null);
      manualEdit.setActiveLookPack(null);
      manualEdit.setAdjustmentsPaths([
        ['look_pack', result.key],
        ['look_pack_amount', null],
      ], 'look_pack');
      window.dispatchEvent(new CustomEvent('redlnx:looks-imported'));
    } catch (error) {
      showToast(userMessage(error, t('manualEdit.chrome.colourMatchFailed'), 'reference-match'), 'error');
    } finally {
      match.busy = false;
    }
  }

  return { match, run };
}
