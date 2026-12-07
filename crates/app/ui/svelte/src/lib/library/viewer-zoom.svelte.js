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

// Portions adapted from immich-app/immich (AGPL-3.0)
const MAX_ZOOM = 10;
const DBLCLICK_ZOOM = 2.5;
const WHEEL_FACTOR = 0.002;

export class ViewerZoom {
  scale = $state(1);
  tx = $state(0);
  ty = $state(0);
  panning = $state(false);
  #lastX = 0;
  #lastY = 0;

  get transform() {
    return `translate(${this.tx}px, ${this.ty}px) scale(${this.scale})`;
  }

  get zoomed() {
    return this.scale > 1;
  }

  reset() {
    this.scale = 1;
    this.tx = 0;
    this.ty = 0;
    this.panning = false;
  }

  #zoomAt(container, clientX, clientY, nextScale) {
    const rect = container.getBoundingClientRect();
    const cx = clientX - rect.left - rect.width / 2;
    const cy = clientY - rect.top - rect.height / 2;
    const next = Math.min(Math.max(nextScale, 1), MAX_ZOOM);
    const ratio = next / this.scale;
    this.tx = cx - (cx - this.tx) * ratio;
    this.ty = cy - (cy - this.ty) * ratio;
    this.scale = next;
    this.#clampPan(rect);
  }

  #clampPan(rect) {
    if (this.scale <= 1) {
      this.tx = 0;
      this.ty = 0;
      return;
    }
    const maxX = (rect.width * (this.scale - 1)) / 2;
    const maxY = (rect.height * (this.scale - 1)) / 2;
    this.tx = Math.min(Math.max(this.tx, -maxX), maxX);
    this.ty = Math.min(Math.max(this.ty, -maxY), maxY);
  }

  wheel(event) {
    event.preventDefault();
    this.#zoomAt(
      event.currentTarget,
      event.clientX,
      event.clientY,
      this.scale * Math.exp(-event.deltaY * WHEEL_FACTOR),
    );
  }

  dblclick(event) {
    event.preventDefault();
    if (this.zoomed) {
      this.reset();
    } else {
      this.#zoomAt(event.currentTarget, event.clientX, event.clientY, DBLCLICK_ZOOM);
    }
  }

  pointerdown(event) {
    if (!this.zoomed) return;
    event.preventDefault();
    this.panning = true;
    this.#lastX = event.clientX;
    this.#lastY = event.clientY;
    event.currentTarget.setPointerCapture?.(event.pointerId);
  }

  pointermove(event) {
    if (!this.panning) return;
    this.tx += event.clientX - this.#lastX;
    this.ty += event.clientY - this.#lastY;
    this.#lastX = event.clientX;
    this.#lastY = event.clientY;
    this.#clampPan(event.currentTarget.getBoundingClientRect());
  }

  pointerup() {
    this.panning = false;
  }
}
