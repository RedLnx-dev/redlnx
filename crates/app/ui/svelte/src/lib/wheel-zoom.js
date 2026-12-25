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


// Zoom by hand over `node`: Ctrl or Cmd with the wheel, and the touchpad's
// pinch, which arrives as the first on Windows and Linux and as a gesture on
// macOS. `plain` takes the wheel alone too, where nothing scrolls.
// `onzoom(factor, event)` gets how much closer, and where the pointer is.
export function wheelZoom(node, { onzoom, plain = false }) {
  let pinch = 1;
  const onWheel = (event) => {
    if (!event.deltaY || !(plain || event.ctrlKey || event.metaKey)) return;
    event.preventDefault();
    const delta = event.deltaY * (event.deltaMode === 1 ? 16 : 1);
    onzoom(Math.exp(-Math.max(-24, Math.min(24, delta)) * 0.01), event);
  };
  const onPinchStart = (event) => {
    event.preventDefault();
    pinch = event.scale;
  };
  const onPinch = (event) => {
    event.preventDefault();
    onzoom(event.scale / pinch, event);
    pinch = event.scale;
  };
  node.addEventListener('wheel', onWheel, { passive: false });
  node.addEventListener('gesturestart', onPinchStart, { passive: false });
  node.addEventListener('gesturechange', onPinch, { passive: false });
  return {
    destroy() {
      node.removeEventListener('wheel', onWheel);
      node.removeEventListener('gesturestart', onPinchStart);
      node.removeEventListener('gesturechange', onPinch);
    },
  };
}
