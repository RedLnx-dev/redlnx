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

export const LOG_STEPS = 1000;

export function parseSliderNumber(value) {
  let text = String(value).trim().replace(/^−/, '-');
  // A single dot or comma stays decimal, matching slider values. Grouping
  // needs a complete pattern; never accept only a numeric prefix.
  if (/^[+-]?(?:\d+(?:[.,]\d*)?|[.,]\d+)(?:[eE][+-]?\d+)?$/.test(text)) {
    text = text.replace(',', '.');
  } else if (/^[+-]?\d{1,3}(?:\.\d{3})+(?:,\d+)?$/.test(text)) {
    text = text.replaceAll('.', '').replace(',', '.');
  } else if (/^[+-]?\d{1,3}(?:,\d{3})+(?:\.\d+)?$/.test(text)) {
    text = text.replaceAll(',', '');
  } else if (/^[+-]?\d{1,3}(?:[ \u00a0\u202f]\d{3})+(?:[.,]\d+)?$/.test(text)) {
    text = text.replace(/[ \u00a0\u202f]/g, '').replace(',', '.');
  } else {
    return null;
  }
  const parsed = Number(text);
  return Number.isFinite(parsed) ? parsed : null;
}

export function backendToLog(value, min, max) {
  const v = Math.max(min, Math.min(max, Number(value)));
  const lnMin = Math.log(min);
  const lnMax = Math.log(max);
  if (lnMax - lnMin === 0) return 0;
  return Math.round(((Math.log(v) - lnMin) / (lnMax - lnMin)) * LOG_STEPS);
}

export function logToBackend(steps, min, max) {
  const s = Math.max(0, Math.min(LOG_STEPS, Math.round(Number(steps)))) / LOG_STEPS;
  const lnMin = Math.log(min);
  const lnMax = Math.log(max);
  return Math.round(Math.exp(lnMin + (lnMax - lnMin) * s));
}
