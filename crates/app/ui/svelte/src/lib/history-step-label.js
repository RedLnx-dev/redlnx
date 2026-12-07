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

// History step label from its raw key (`exposure`, `hsl.red.saturation`, or
// `adjustments`). Each segment translates under `manualEdit.field` (~200 words
// instead of ~600 paths), else humanised English.

import { t } from './i18n.js';

// Segments whose humanised form is an acronym, not a capitalised word.
const ACRONYMS = new Set(['hsl', 'hdr', 'iso', 'wb', 'nr', 'ai', 'lut', 'cm', 'lr', 'xmp']);

function humanizeSegment(segment) {
  const key = `manualEdit.field.${segment}`;
  const translated = t(key);
  if (translated !== key) return translated;
  return segment
    .split('_')
    .filter(Boolean)
    .map((word) => (ACRONYMS.has(word) ? word.toUpperCase() : word.charAt(0).toUpperCase() + word.slice(1)))
    .join(' ');
}

/// Scope and last segment apart, so a narrow row clips the scope, not the
/// field.
export function historyStepParts(key) {
  const label = historyStepLabel(key);
  const segments = String(key ?? '').split('.');
  if (segments.length < 2) return { scope: '', leaf: label };
  return {
    scope: segments.slice(0, -1).map(humanizeSegment).join(', '),
    leaf: humanizeSegment(segments.at(-1)),
  };
}

/// `key` is the raw store key, or null/undefined for timeline state 0.
export function historyStepLabel(key) {
  if (key === null || key === undefined) return t('manualEdit.history.stepOrigin');
  if (key === 'adjustments') return t('manualEdit.history.stepSettings');
  if (key === 'restored') return t('manualEdit.history.stepRestored');
  if (key === 'external') return t('manualEdit.history.stepExternal');
  return String(key).split('.').map(humanizeSegment).join(', ');
}
