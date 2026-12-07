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

// Journaled batch style apply and rollback shared by Styles (Apply mode),
// Export (style-before-export / XMP), and the Edit Styles rail.
import { describeRollback } from './library/undo-report.js';
import {
  commitBatchApply,
  onBatchApplyProgress,
  planBatchApply,
  undoBatchApply,
} from './batch-bridge.js';

export async function runStyleBatch(request, { onprogress, cancelled } = {}) {
  // The progress of the plan's passes and then of the writing.
  const unlisten = onprogress && onBatchApplyProgress(onprogress);
  let plan;
  let report;
  try {
    plan = await planBatchApply(request.styleId, request.photos, request.intensity ?? 100, Boolean(request.uniform));
    if (cancelled?.()) throw new Error('cancelled');
    report = await commitBatchApply(plan.plan);
  } finally {
    unlisten?.then((stop) => stop?.()).catch(() => {});
  }
  window.dispatchEvent(
    new CustomEvent('redlnx:batch-undo-available', {
      detail: { batchId: report.batch_id, count: report.applied, styleName: request.styleName || '' },
    }),
  );
  return { plan: plan.plan, report };
}

export async function undoStyleBatch(batchId) {
  const outcome = describeRollback(await undoBatchApply(batchId));
  if (!outcome.skipped.length) {
    window.dispatchEvent(new CustomEvent('redlnx:batch-undo-cleared', { detail: { batchId } }));
  }
  return outcome;
}
