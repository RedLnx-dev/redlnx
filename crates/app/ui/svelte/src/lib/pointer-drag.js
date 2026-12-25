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

export function beginPointerDrag(event, { threshold = 5, onstart, onmove, onfinish }) {
  if (event.button !== 0) return;
  const { clientX: x, clientY: y, pointerId } = event;
  const surface = event.currentTarget;
  let dragging = false;
  let frame = null;
  let latest = null;

  const paint = () => {
    frame = null;
    onmove(latest);
  };

  const move = (motion) => {
    if (motion.pointerId !== pointerId) return;
    if (!dragging) {
      if (Math.hypot(motion.clientX - x, motion.clientY - y) < threshold) return;
      dragging = true;
      surface?.setPointerCapture?.(pointerId);
      onstart(motion);
    }
    motion.preventDefault();
    latest = motion;
    if (frame === null) frame = requestAnimationFrame(paint);
  };

  const finish = (end, cancelled = false) => {
    if (end.pointerId !== undefined && end.pointerId !== pointerId) return;
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', finish);
    window.removeEventListener('pointercancel', cancel);
    window.removeEventListener('keydown', keydown, true);
    window.removeEventListener('blur', cancel);
    surface?.removeEventListener?.('lostpointercapture', cancel);
    if (frame !== null) cancelAnimationFrame(frame);
    // A release can arrive before the scheduled frame or over a new target.
    if (dragging && !cancelled) onmove(end);
    if (cancelled && surface?.hasPointerCapture?.(pointerId)) surface.releasePointerCapture(pointerId);
    onfinish(end, { dragging, cancelled });
  };

  const cancel = (end) => finish(end, true);
  const keydown = (pressed) => {
    if (pressed.key !== 'Escape') return;
    // It ends the drag, not the window the drag is in.
    if (dragging) {
      pressed.preventDefault();
      pressed.stopPropagation();
    }
    cancel(pressed);
  };

  window.addEventListener('pointermove', move, { passive: false });
  window.addEventListener('pointerup', finish);
  window.addEventListener('pointercancel', cancel);
  window.addEventListener('keydown', keydown, true);
  window.addEventListener('blur', cancel);
  surface?.addEventListener?.('lostpointercapture', cancel);
}
