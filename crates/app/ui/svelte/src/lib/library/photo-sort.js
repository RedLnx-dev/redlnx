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

export const PHOTO_SORT_OPTIONS = [
  { value: 'relevance:desc', label: 'catalog.sortRelevance' },
  { value: 'date:desc', label: 'catalog.sortDateDesc' },
  { value: 'date:asc', label: 'catalog.sortDateAsc' },
  { value: 'name:asc', label: 'catalog.sortNameAsc' },
  { value: 'name:desc', label: 'catalog.sortNameDesc' },
  { value: 'rating:desc', label: 'catalog.sortRatingDesc' },
  { value: 'rating:asc', label: 'catalog.sortRatingAsc' },
  { value: 'random:desc', label: 'catalog.sortRandom' },
];

export const DEFAULT_PHOTO_SORT = { key: 'relevance', dir: 'desc' };

export function parsePhotoSort(value) {
  const [key, dir] = String(value).split(':');
  return { key, dir };
}

export function photoSortSeed() {
  return Math.floor(Math.random() * 2 ** 31);
}

export function photoSortParam(sort, seed) {
  if (!sort || sort.key === 'relevance') return null;
  return { key: sort.key, dir: sort.dir, seed };
}
