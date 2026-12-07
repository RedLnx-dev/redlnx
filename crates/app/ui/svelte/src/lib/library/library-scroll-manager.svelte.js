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

import { VirtualScrollManager } from './VirtualScrollManager.svelte.js';
import { getJustifiedLayout, emptyGeometry } from './layout-utils.js';
import { visiblePositionIndices } from './library-grid-work.js';

export class LibraryScrollManager extends VirtualScrollManager {
  #aspectRatios = [];
  scrollTopValue = $state(0);
  layout = $state(emptyGeometry());

  positions = $derived(this.layout.result.boxes);

  visibleIndices = $derived.by(() => {
    const positions = this.positions;
    if (positions.length === 0) return [];
    const buffer = this.rowHeight * 2;
    const min = this.visibleWindow.top - buffer;
    const max = this.visibleWindow.bottom + buffer;
    return visiblePositionIndices(positions, min, max);
  });

  get scrollTop() {
    return this.scrollTopValue;
  }

  setAssets(assets) {
    this.#aspectRatios = assets.map((a) => a.aspectRatio);
    this.#recompute();
  }

  updateViewportGeometry(_) {
    this.#recompute();
  }

  #recompute() {
    if (this.hasEmptyViewport || this.#aspectRatios.length === 0) return;
    const layout = getJustifiedLayout(this.#aspectRatios, this.justifiedLayoutOptions);
    this.layout = layout;
    this.bodySectionHeight = layout.containerHeight;
  }
}
