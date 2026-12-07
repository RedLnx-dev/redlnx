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

export function browseCardQuery(text) {
  return String(text ?? '').trim().toLocaleLowerCase();
}

export function filterBrowse(items, search, nameKey) {
  const needle = search.trim().toLowerCase();
  if (!needle) return items;
  return items.filter((item) => String(item[nameKey] ?? '').toLowerCase().includes(needle));
}

export function timestampOf(value) {
  const parsed = Date.parse(value ?? '');
  return Number.isFinite(parsed) ? parsed : null;
}

function compareDate(left, right, dir) {
  const a = timestampOf(left);
  const b = timestampOf(right);
  if (a == null || b == null) return (a == null ? 1 : 0) - (b == null ? 1 : 0);
  return (a - b) * dir;
}

export function sortBrowse(items, sort, nameKey, dateKey = 'date') {
  const dir = sort.dir === 'desc' ? -1 : 1;
  const byName = (a, b) => String(a[nameKey]).localeCompare(String(b[nameKey]));
  const sorted = [...items];
  if (sort.key === 'count') {
    sorted.sort((a, b) => ((a.count ?? 0) - (b.count ?? 0)) * dir || byName(a, b));
  } else if (sort.key === 'date') {
    sorted.sort((a, b) => compareDate(a[dateKey], b[dateKey], dir) || byName(a, b));
  } else {
    sorted.sort((a, b) => byName(a, b) * dir);
  }
  return sorted;
}

export function sortBrowseSecondary(items, sort, nameKey, isSecondary, dateKey = 'date') {
  const primary = items.filter((item) => !isSecondary(item));
  const secondary = items.filter(isSecondary);
  return [
    ...sortBrowse(primary, sort, nameKey, dateKey),
    ...sortBrowse(secondary, sort, nameKey, dateKey),
  ];
}
