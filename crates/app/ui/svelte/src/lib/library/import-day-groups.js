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

import { t } from '../i18n.js';

const DAY_FORMAT = { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' };

// `takenAt` spells the photo's wall clock as UTC, as the library's capture
// dates do: read in UTC, it names the day the photo was taken.
export function dayKeyOf(item) {
  const ms = Number(item?.takenAt || 0);
  if (!ms) return '';
  const date = new Date(ms);
  return `${date.getUTCFullYear()}-${date.getUTCMonth() + 1}-${date.getUTCDate()}`;
}

// Day selection resolves against the scan, not the pages mounted by the grid.
export async function loadDayCandidates(item, total, loadPage) {
  const day = dayKeyOf(item);
  const result = [];
  let offset = 0;
  while (offset < total) {
    const page = await loadPage(offset);
    if (!page?.length) throw new Error(t('catalog.importScanUnavailable'));
    for (const candidate of page) {
      if (dayKeyOf(candidate) === day) result.push(candidate);
      else if (result.length) return result;
    }
    offset += page.length;
  }
  return result;
}

function dayLabelOf(item, key) {
  if (!key) return t('catalog.noDate');
  return new Date(Number(item.takenAt)).toLocaleDateString(undefined, { ...DAY_FORMAT, timeZone: 'UTC' });
}

export function groupsByDay(items, sort) {
  const list = Array.isArray(items) ? items : [];
  if (!String(sort || '').startsWith('date:')) {
    return list.length ? [{ key: 'all', label: '', offset: 0, items: list }] : [];
  }
  const groups = [];
  let current = null;
  let currentDayKey = null;
  for (const [index, item] of list.entries()) {
    const dayKey = dayKeyOf(item);
    if (!current || currentDayKey !== dayKey) {
      current = { key: `day:${dayKey}:${index}`, label: dayLabelOf(item, dayKey), offset: index, items: [] };
      currentDayKey = dayKey;
      groups.push(current);
    }
    current.items.push(item);
  }
  return groups;
}
