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

export const libraryTimeline = $state({
  visible: false,
  months: [],
  total: 0,
  // The total counts what is loaded so far and the list has more.
  open: false,
  scrollTop: 0,
  viewportHeight: 0,
  totalHeight: 0,
  jumpTop: 0,
  jumpRevision: 0,
});

export function setTimelineTotal(total, open = false) {
  libraryTimeline.total = total;
  libraryTimeline.open = open;
}

export function publishTimeline({ months, scrollTop, viewportHeight, totalHeight }) {
  libraryTimeline.months = months;
  libraryTimeline.scrollTop = scrollTop;
  libraryTimeline.viewportHeight = viewportHeight;
  libraryTimeline.totalHeight = totalHeight;
}

export function setTimelineVisible(visible) {
  libraryTimeline.visible = visible;
}

export function requestTimelineJump(top) {
  libraryTimeline.jumpTop = top;
  libraryTimeline.jumpRevision += 1;
}
