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

const WHEEL_MODE_LINE = 1;
const WHEEL_MODE_PAGE = 2;
const WHEEL_LINE_PX = 16;
const WHEEL_PAGE_RATIO = 0.9;

function wheelDistance(event, extent) {
  if (event.deltaMode === WHEEL_MODE_LINE) return event.deltaY * WHEEL_LINE_PX;
  if (event.deltaMode === WHEEL_MODE_PAGE) return event.deltaY * extent * WHEEL_PAGE_RATIO;
  return event.deltaY;
}

// A mouse wheel only reports vertical deltas: map them onto a horizontal strip.
// Trackpads already scroll it natively through deltaX.
export function scrollStripOnWheel(event, strip) {
  if (!strip || event.ctrlKey || event.deltaY === 0) return;
  if (strip.scrollWidth - strip.clientWidth <= 0) return;
  const before = strip.scrollLeft;
  strip.scrollLeft = before + wheelDistance(event, strip.clientWidth);
  if (strip.scrollLeft !== before) event.preventDefault();
}
