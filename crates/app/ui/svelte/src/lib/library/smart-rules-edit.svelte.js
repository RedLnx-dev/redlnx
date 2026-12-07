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

// Editing the rules of a smart collection reuses the filter drawer: the grid
// runs the saved query live while the panel changes it, and the panel saves
// it back to the same collection instead of creating a new one.
import { applyComposedFilter } from './library-filter.svelte.js';
import { setViewMode } from './library-view.svelte.js';
import { toggleFilterDrawer } from './filter-drawer.svelte.js';

export const smartRulesEdit = $state({ id: null, name: '' });

export function editSmartRules(node) {
  const query = node.query || {};
  const facets = Object.fromEntries(
    Object.entries(query.facets || {}).filter(([, value]) => value !== null && value !== undefined),
  );
  setViewMode('grid');
  applyComposedFilter(query.residual_text || '', Object.keys(facets).length ? facets : null, node.label);
  smartRulesEdit.id = node.id;
  smartRulesEdit.name = node.label;
  toggleFilterDrawer(true);
}

export function endSmartRulesEdit() {
  smartRulesEdit.id = null;
  smartRulesEdit.name = '';
}
