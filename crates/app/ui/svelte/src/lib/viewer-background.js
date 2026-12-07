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

const KEY = 'redlnx.manualEdit.viewer.background';

export const VIEWER_BACKGROUNDS = Object.freeze([
  { key: 'white', token: 'var(--viewer-bg-white)', labelKey: 'manualEdit.viewer.bgWhite', tone: 'dark' },
  { key: 'pearl', token: 'var(--viewer-bg-pearl)', labelKey: 'manualEdit.viewer.bgPearl', tone: 'dark' },
  { key: 'silver', token: 'var(--viewer-bg-silver)', labelKey: 'manualEdit.viewer.bgSilver', tone: 'dark' },
  { key: 'grey', token: 'var(--viewer-bg-neutral)', labelKey: 'manualEdit.viewer.bgNeutral', tone: 'dark' },
  {
    key: 'graphite',
    token: 'var(--viewer-bg-graphite)',
    labelKey: 'manualEdit.viewer.bgGraphite',
    tone: 'light',
  },
  {
    key: 'charcoal',
    token: 'var(--viewer-bg-charcoal)',
    labelKey: 'manualEdit.viewer.bgCharcoal',
    tone: 'light',
  },
  { key: 'carbon', token: 'var(--viewer-bg-carbon)', labelKey: 'manualEdit.viewer.bgCarbon', tone: 'light' },
  { key: 'black', token: 'var(--viewer-bg-black)', labelKey: 'manualEdit.viewer.bgBlack', tone: 'light' },
]);

const BACKGROUND_BY_KEY = new Map(VIEWER_BACKGROUNDS.map((background) => [background.key, background]));
const DEFAULT_BACKGROUND = BACKGROUND_BY_KEY.get('charcoal');

export function getViewerBackground(key) {
  return BACKGROUND_BY_KEY.get(key) ?? DEFAULT_BACKGROUND;
}

export function loadViewerBackground() {
  try {
    return getViewerBackground(localStorage.getItem(KEY)).key;
  } catch (_) {
    return DEFAULT_BACKGROUND.key;
  }
}

export function saveViewerBackground(key) {
  if (!BACKGROUND_BY_KEY.has(key)) return;
  try {
    localStorage.setItem(KEY, key);
  } catch (_) {
    void 0;
  }
}
