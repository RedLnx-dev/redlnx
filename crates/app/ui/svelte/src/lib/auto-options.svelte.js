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

// Shared state for the compound Auto control across Classic and Smart views:
// persisted option toggles and the in-flight lock.

const OPTS_KEY = 'redlnx.manualEdit.autoOptions';
const KEYS = ['straighten', 'crop', 'wb', 'smart'];

function loadOptions() {
  const initial = { straighten: false, crop: false, wb: false, smart: true };
  try {
    const parsed = JSON.parse(localStorage.getItem(OPTS_KEY) || 'null');
    if (parsed && typeof parsed === 'object') {
      for (const key of KEYS) initial[key] = Boolean(parsed[key]);
    }
  } catch (_) {}
  return initial;
}

export const autoOptions = $state(loadOptions());
export const autoState = $state({ busy: false });

export function toggleAutoOption(key) {
  if (!KEYS.includes(key)) return;
  autoOptions[key] = !autoOptions[key];
  try {
    localStorage.setItem(OPTS_KEY, JSON.stringify({
      straighten: autoOptions.straighten,
      crop: autoOptions.crop,
      wb: autoOptions.wb,
      smart: autoOptions.smart,
    }));
  } catch (_) {}
}
