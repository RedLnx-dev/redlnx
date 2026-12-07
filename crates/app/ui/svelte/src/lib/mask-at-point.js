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

// Masks made from one point of the photo: the area a click selects, and the
// colour or luminance a Range mask picks. Points are fractions of the displayed
// photo. Shared by the viewer's own tools and the mask picker.
import { manualEdit } from './store-bridge.js';
import { createMask, maskData, maskKind, nextMaskName, withClickSelection } from './masks.js';
import { combineMask, findMask, rootOf, updateMaskList } from './mask-tree.js';
import { maskUiState, selectMask } from './mask-ui-state.svelte.js';
import { requestPointColor } from './point-color-request.js';
import { pickToBand } from './range-band.js';
import { createClickSelection, pickNativePointColor } from '../../features/manual-edit/api.js';

/// The area a click at `point` selects: with a join `mode`, a component of the
/// open mask's group; else the `target` mask's own area redrawn, or a new mask.
export async function applyClickSelection(point, { target = '', mode = '' } = {}) {
  // The backend runs the model, mints the id and binds the raster BEFORE the
  // mask exists here, so the panel never shows a selection with nothing behind it.
  const selection = await createClickSelection([{ x: point.x, y: point.y, positive: true }], null);
  const masks = manualEdit.getState()?.adjustments?.masks ?? [];
  const root = mode ? rootOf(masks, maskUiState.activeId) : null;
  if (root) {
    const subject = maskData(createMask('Subject'));
    const component = { Subject: withClickSelection(subject, selection.maskId) };
    manualEdit.setAdjustmentField('masks', combineMask(masks, maskData(root).id, mode, component, crypto.randomUUID()));
  } else if (target && findMask(masks, target)) {
    manualEdit.setAdjustmentField('masks', updateMaskList(masks, target, (data) => withClickSelection(data, selection.maskId)));
  } else {
    const subject = maskData(createMask('Subject'));
    const mask = { Subject: withClickSelection({ ...subject, name: nextMaskName(masks) }, selection.maskId) };
    manualEdit.setAdjustmentField('masks', [mask, ...masks]);
  }
  selectMask(selection.maskId, !root);
}

/// Range mask `id` picks the colour (or the luminance) under `point`, while
/// `current()` still holds for the answer.
export function pickRangeAt(point, id, current = () => true) {
  return requestPointColor(
    manualEdit,
    (state) => pickNativePointColor(point.x, point.y, id, state, true),
    (result) => {
      const masks = manualEdit.getState()?.adjustments?.masks ?? [];
      const mask = findMask(masks, id);
      if (!mask || !current() || !Array.isArray(result?.sampleRgb)) return;
      const data = maskData(mask);
      const kind = maskKind(mask) === 'LuminanceRange' ? 'LuminanceRange' : 'ColorRange';
      const fields = pickToBand(kind, result.sampleRgb, data.color_range ?? {}, data.luminance_range ?? {});
      manualEdit.setAdjustmentField('masks', updateMaskList(masks, id, (entry) => ({ ...entry, ...fields })));
    },
  );
}
