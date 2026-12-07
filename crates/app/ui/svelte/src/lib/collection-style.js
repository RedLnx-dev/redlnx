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

export const COLLECTION_COLORS = [
  { slug: 'red', token: 'var(--slider-swatch-red)' },
  { slug: 'orange', token: 'var(--slider-swatch-orange)' },
  { slug: 'yellow', token: 'var(--slider-swatch-yellow)' },
  { slug: 'green', token: 'var(--slider-swatch-green)' },
  { slug: 'aqua', token: 'var(--slider-swatch-aqua)' },
  { slug: 'blue', token: 'var(--slider-swatch-blue)' },
  { slug: 'purple', token: 'var(--slider-swatch-purple)' },
  { slug: 'magenta', token: 'var(--slider-swatch-magenta)' },
];

export const COLLECTION_ICONS = [
  'wedding',
  'concert',
  'portrait',
  'landscape',
  'street',
  'travel',
  'family',
  'sport',
  'nature',
  'studio',
  'night',
];

// Shown behind "Show more" in the icon picker; a collection already using one
// opens the picker expanded.
export const COLLECTION_ICONS_MORE = [
  'camera',
  'film',
  'star',
  'heart',
  'flower',
  'tree',
  'paw',
  'bird',
  'car',
  'boat',
  'building',
  'house',
  'church',
  'coffee',
  'cake',
  'gift',
  'music',
  'snow',
  'sun',
  'rain',
  'beach',
  'pin',
  'briefcase',
  'cap',
  'misc',
];

const tokenBySlug = new Map(COLLECTION_COLORS.map((color) => [color.slug, color.token]));
const iconSlugs = new Set([...COLLECTION_ICONS, ...COLLECTION_ICONS_MORE]);

export function collectionColorToken(slug) {
  return tokenBySlug.get(slug) ?? null;
}

export function collectionIconSlug(slug) {
  return iconSlugs.has(slug) ? slug : null;
}
