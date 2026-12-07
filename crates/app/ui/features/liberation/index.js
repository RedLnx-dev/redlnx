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

import { t } from '../../i18n/index.js';

// External destinations for the redirect block. Three NGOs first, then the
// deliberately self-aware Ko-fi coda. URLs intentionally point at donate /
// support pages where possible so the click lands somewhere actionable.
export const REDIRECT_NGOS = [
  { id: 'emergency', icon: 'redCross', tKey: 'liberation.redirectEmergency', url: 'https://www.emergency.it/dona/' },
  { id: 'unrwa',     icon: 'shelter',  tKey: 'liberation.redirectUnrwa',     url: 'https://donate.unrwa.org/' },
  { id: 'fsf',       icon: 'penguin',  tKey: 'liberation.redirectFsf',       url: 'https://www.fsf.org/donate/' },
];

export const REDIRECT_KOFI = {
  id: 'kofi',
  icon: 'kofi',
  tKey: 'liberation.redirectKofi',
  url: 'https://ko-fi.com/redlnx',
};

export function clampNumber(value, min, max) {
  if (!Number.isFinite(value)) return min;
  return Math.max(min, Math.min(max, value));
}

export function computeEquivalences(seconds) {
  if (!seconds || seconds < 60) {
    return [
      { icon: 'horizon', value: '—', labelKey: 'liberation.equivEmpty' }
    ];
  }
  const days = seconds / 86400;
  const weeks = days / 7;
  return [
    { icon: 'coffee',  value: fmtCount(seconds / 240),   labelKey: 'liberation.equivCoffee' },
    { icon: 'film',    value: fmtCount(seconds / 5400),  labelKey: 'liberation.equivFilm' },
    { icon: 'tv',      value: fmtCount(seconds / 2700),  labelKey: 'liberation.equivTv' },
    { icon: 'walk',    value: fmtCount(seconds / 1800),  labelKey: 'liberation.equivWalk' },
    { icon: 'sleep',   value: fmtCount(seconds / 28800), labelKey: 'liberation.equivSleep' },
    { icon: 'book',    value: fmtCount(seconds / 1800),  labelKey: 'liberation.equivBook' },
    { icon: 'horizon', value: weeks >= 1 ? `${weeks.toFixed(1)} sett` : `${days.toFixed(1)} giorni`, labelKey: 'liberation.equivHorizon' },
    { icon: 'run',     value: fmtCount(seconds / 2400),  labelKey: 'liberation.equivRun' }
  ];
}

export function fmtCount(value) {
  if (!isFinite(value) || value < 0) return '—';
  if (value < 0.1) return '<0.1';
  if (value < 10) return value.toFixed(1);
  return Math.round(value).toLocaleString('it-IT');
}

export function formatDuration(seconds) {
  if (!seconds || seconds < 1) return `0 ${t('liberation.unitSec')}`;
  if (seconds < 60) return `${Math.round(seconds)} ${t('liberation.unitSec')}`;
  if (seconds < 3600) return `${Math.round(seconds / 60)} ${t('liberation.unitMin')}`;
  const hours = seconds / 3600;
  if (hours < 24) return `${hours.toFixed(1)} ${t('liberation.unitHour')}`;
  return `${(hours / 24).toFixed(2)} ${t('home.liberationDays')}`;
}
