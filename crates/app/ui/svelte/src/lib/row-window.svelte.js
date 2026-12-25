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

// The rows of a long list of even rows that are on screen, with a few more on
// either side: a list of thousands draws a screenful. `across` is for a strip
// that scrolls sideways, whose rows are its tiles.

export class RowWindow {
  width = $state(0);
  #top = $state(0);
  #height = $state(0);
  #node = null;

  constructor(overscan = 4, across = false) {
    this.overscan = overscan;
    this.across = across;
  }

  /// The scrolling element, as an action.
  attach = (node) => {
    this.#node = node;
    const measure = () => {
      this.width = node.clientWidth;
      this.#height = this.across ? node.clientWidth : node.clientHeight;
    };
    // Right to left, a strip scrolls below zero.
    const scrolled = () => (this.#top = this.across ? Math.abs(node.scrollLeft) : node.scrollTop);
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    node.addEventListener('scroll', scrolled, { passive: true });
    measure();
    return {
      destroy: () => {
        observer.disconnect();
        node.removeEventListener('scroll', scrolled);
        this.#node = null;
      },
    };
  };

  /// `[first, end)` of `count` rows of `size` pixels.
  range(count, size) {
    const first = Math.max(0, Math.floor(this.#top / size) - this.overscan);
    return [Math.min(first, count), Math.min(count, Math.ceil((this.#top + this.#height) / size) + this.overscan)];
  }

  /// Scrolls just enough to have row `index` in full.
  reveal(index, size) {
    if (!this.#node) return;
    const top = index * size;
    if (top < this.#node.scrollTop) this.#node.scrollTop = top;
    else if (top + size > this.#node.scrollTop + this.#node.clientHeight) {
      this.#node.scrollTop = top + size - this.#node.clientHeight;
    }
  }
}
