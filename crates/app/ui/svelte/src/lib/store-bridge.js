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

// Exposes the vanilla manual-edit store (features/manual-edit/state.js) to the
// Svelte islands. It stays external to the bundle (build.js
// `externalVanillaTree`): bundling it would fork the store. Its `subscribe`
// already meets Svelte's store contract.
//
// The specifier is relative to the built output (dist/<entry>.js), since Bun
// keeps external specifiers verbatim: keep it in sync with the dist depth.
import * as manualEdit from '../../features/manual-edit/state.js';
import * as core from '../../core/state.js';
import { createSelector, createWritable } from './store-select.js';

export {
  recordCollectionVisit,
  readCollectionHistory,
} from '../../features/recent-collections.js';

/**
 * The whole manual-edit state as a Svelte readable store.
 * Usage in a component:  `$manualEditStore.adjustments.exposure`
 */
export const manualEditStore = { subscribe: manualEdit.subscribe };

export { photoEdit } from './photo-edit.svelte.js';

/**
 * The store module itself. Islands dispatch through its setters
 * (`manualEdit.setAdjustmentField`, …), never a parallel one.
 */
export { manualEdit };

/**
 * The app-wide vanilla state (`core/state.js`) as a Svelte readable.
 * Usage in a component:  `$coreStore.packs`
 */
export const coreStore = { subscribe: core.subscribe };

/**
 * The module itself, for one-off reads outside a reactive context or writes.
 */
export { core };

/**
 * Svelte readable over a slice of the state.
 *   const exposure = selectReadable((s) => s.adjustments?.exposure);   // then `$exposure`
 *
 * `equals` is the explicit gate between the store's notify and this slice's
 * emission: default `Object.is` (primitives by value, objects by reference);
 * pass a comparator for a slice rebuilt on every notify. The initial value is
 * always emitted.
 */
export function selectReadable(selector, equals = Object.is) {
  return createSelector(manualEdit.subscribe, selector, equals);
}

/**
 * Svelte writable bound to a slice. `select(state)` reads the slice; `dispatch(v)`
 * routes the new value back through a store setter, so `bind:` writes reach
 * every subscriber. Emissions are gated like `selectReadable`'s.
 *   const exposure = selectWritable((s) => s.adjustments?.exposure,
 *                                (v) => manualEdit.setAdjustmentField('exposure', v));
 *   // <input type="range" bind:value={$exposure} />
 */
export function selectWritable(select, dispatch, equals = Object.is) {
  return createWritable(manualEdit.subscribe, manualEdit.getState, select, dispatch, equals);
}
