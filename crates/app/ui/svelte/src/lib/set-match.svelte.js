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

// "Match to this photo" from the develop: the photos marked in the filmstrip
// levelled onto the one open. Proposal first, nothing written until Apply,
// which goes through the style apply's batch commit; the toast that confirms
// it carries that batch's undo.

import { commitBatchApply, undoBatchApply } from './batch-bridge.js';
import { isFilmstripCopy } from './filmstrip-scope.js';
import { t } from './i18n.js';
import { manualEdit } from './store-bridge.js';
import { traySelectionAssets } from './tray-selection.svelte.js';
import { setMatchPropose } from '../../features/manual-edit/api.js';
import { showToast } from '../../shared/toast.js';
import { userMessage } from '../../shared/user-error.js';

const failed = (err) => showToast(userMessage(err, t('manualEdit.setMatch.failed'), 'set-match'), 'error');

export function createSetMatch() {
  const match = $state({ open: false, busy: false, proposal: null, guidePath: '' });

  /// The marked photos the match would write: masters other than the open one.
  function targets(openPath) {
    return traySelectionAssets().filter((asset) => !isFilmstripCopy(asset) && asset.path !== openPath);
  }

  async function start() {
    const session = manualEdit.getState();
    const paths = [...new Set(targets(session.photoPath).map((asset) => asset.path))];
    if (!paths.length || !session.adjustments || match.busy) return;
    match.busy = true;
    try {
      const proposal = await setMatchPropose(paths, session.photoPath, session.adjustments);
      if (proposal.kind === 'multiEnvironment') {
        showToast(t('manualEdit.setMatch.lights', { count: proposal.groups.length }), 'info');
      } else if (!proposal.photos.some((photo) => photo.changed)) {
        showToast(t('manualEdit.setMatch.already'), 'info');
      } else {
        match.proposal = proposal;
        match.guidePath = session.photoPath;
        match.open = true;
      }
    } catch (err) {
      failed(err);
    } finally {
      match.busy = false;
    }
  }

  async function apply() {
    const proposal = match.proposal;
    if (!proposal || match.busy) return;
    match.busy = true;
    try {
      const report = await commitBatchApply(proposal.plan);
      close();
      showToast(t('manualEdit.setMatch.done', { count: report.applied }), 'info', {
        action: t('manualEdit.setMatch.undo'),
        onaction: () => undoBatchApply(report.batch_id)
          .then(() => showToast(t('manualEdit.setMatch.undone'), 'info'))
          .catch(failed),
      });
    } catch (err) {
      failed(err);
    } finally {
      match.busy = false;
    }
  }

  function close() {
    match.open = false;
    match.proposal = null;
  }

  return { match, targets, start, apply, close };
}
