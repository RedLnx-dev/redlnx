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

import { MASK_FAMILIES, maskData, maskId, maskKind, maskType } from './masks.js';
import { MASK_COMBINATION_MODES } from './mask-tree.js';
import { openContextMenu } from './context-menu.svelte.js';
import MaskTypeIcon from '../atoms/MaskTypeIcon.svelte';
import { openMaskRefine } from './mask-ui-state.svelte.js';
import { openSettingsAt } from './settings-anchor.js';
import { t } from './i18n.js';

/// A mask type's icon beside its name in a menu.
export const maskTypeGlyph = (type) => ({ component: MaskTypeIcon, props: { type } });

/// The path `Invert` flips: the mask's own, or a range's active band.
export function invertPath(mask) {
  const data = maskData(mask);
  if ('invert' in data) return 'invert';
  const kind = maskKind(mask);
  if (kind === 'ColorRange') return 'color_range.invert';
  if (kind === 'LuminanceRange') return 'luminance_range.invert';
  return null;
}

export function maskContextMenu(event, mask, actions) {
  const point = { clientX: event.clientX, clientY: event.clientY, currentTarget: event.currentTarget, preventDefault() {}, stopPropagation() {} };
  const item = (id, key, onselect, extra = {}) => ({ id, label: t(`manualEdit.masks.${key}`), onselect, ...extra });
  const invert = invertPath(mask);
  const inverted = invert?.split('.').reduce((value, key) => value?.[key], maskData(mask));
  const refined = Object.values(maskData(mask).adjustments?.selection_refinement ?? {}).some((value) => value !== 0);
  // The Settings quality tier picks the model these two are drawn with.
  const tiered = maskType(mask) === 'Background' || (maskType(mask) === 'Subject' && maskKind(mask) !== 'Object');
  actions.select();
  openContextMenu(event, [
    [actions.rename && item('rename', 'rename', actions.rename), item('duplicate', 'duplicate', actions.duplicate),
      item('invert', 'invert', () => actions.update(invert, !inverted), { selected: !!inverted, disabled: !invert }),
      item('refine', 'refineEdgesMenu', () => openMaskRefine(maskId(mask)), { selected: refined }),
      tiered && item('quality', 'maskQuality', () => openSettingsAt('masks'))],
    MASK_COMBINATION_MODES.map((mode) => item(mode, `combineWith.${mode}`, () => {
      openContextMenu(point, MASK_FAMILIES.map((family) => family.types.map((type) =>
        item(type, `types.${type}`, () => actions.combine(mode, type), { glyph: maskTypeGlyph(type) }))));
    })),
    [item('delete', 'delete', actions.remove, { danger: true })],
  ]);
}
