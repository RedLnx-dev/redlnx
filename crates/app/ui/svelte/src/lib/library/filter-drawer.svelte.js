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

// The smart filter lives in one drawer on the right of the library, opened
// from its edge handle or from the search bar's filter button; every view
// (grid, folders, collections) shares it, so there is one open state.
//
// On a wide screen the drawer pushes the grid aside, so the results are seen
// changing while you filter; on a laptop it covers the grid over a scrim.
const PUSH_QUERY = '(min-width: 1440px)';

// The same drawer carries the catalog panel (health, linked catalogs, grid
// look): opened from the catalog button, it shows beside the grid so the grid
// settings are seen acting while they move.
// `revision` moves when the filter changes outside the panel (a condition
// removed from the bar over the grid): an open panel is rebuilt on it.
export const filterDrawer = $state({ open: false, push: false, mode: 'filters', revision: 0 });

// The duplicates review is a modal of its own, opened from the catalog panel.
export const dedupReview = $state({ open: false });

if (typeof window !== 'undefined' && window.matchMedia) {
  const media = window.matchMedia(PUSH_QUERY);
  filterDrawer.push = media.matches;
  media.addEventListener?.('change', (event) => (filterDrawer.push = event.matches));
}

export function toggleFilterDrawer(force) {
  const open = typeof force === 'boolean' ? force : !(filterDrawer.open && filterDrawer.mode === 'filters');
  if (open) filterDrawer.mode = 'filters';
  filterDrawer.open = open;
}

export function toggleCatalogDrawer(force) {
  const open = typeof force === 'boolean' ? force : !(filterDrawer.open && filterDrawer.mode === 'catalog');
  if (open) filterDrawer.mode = 'catalog';
  filterDrawer.open = open;
}
