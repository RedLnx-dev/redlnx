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

// The webview's own keys act on the page, not on the app: reload starts it over,
// find, save, source, downloads and caret browsing open a browser's interface, print
// puts the whole window on paper (sheets go through `global.print`). The app's
// shortcuts on the same keys still run. A dev build, served from a port, keeps reload.
const WEBVIEW_KEYS = ['f', 'g', 'j', 'p', 's', 'u'];

export function blockWebviewKeys() {
  const served = location.port !== '';
  document.addEventListener(
    'keydown',
    (event) => {
      // AltGr reads as Ctrl+Alt and types letters.
      const command = (event.ctrlKey || event.metaKey) && !event.altKey;
      const isKey = (key) => event.code === `Key${key.toUpperCase()}` || event.key?.toLowerCase() === key;
      const reload = event.code === 'F5' || (command && isKey('r'));
      const browser = event.code === 'F3' || event.code === 'F7' || (command && WEBVIEW_KEYS.some(isKey));
      if (browser || (reload && !served)) event.preventDefault();
    },
    true,
  );
}
