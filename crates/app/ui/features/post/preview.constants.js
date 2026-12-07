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

//! Post preview feature: static constants. Pure data: no DOM, no app state,
//! no imports.

export const POST_PREVIEW_THUMBNAIL_SIZE = 420;
export const POST_PREVIEW_THUMBNAIL_FALLBACK_SIZE = 900;

export const EXT_BRAND = {
  raf: 'Fujifilm',
  arw: 'Sony', srf: 'Sony', sr2: 'Sony',
  nef: 'Nikon', nrw: 'Nikon',
  cr2: 'Canon', cr3: 'Canon',
  orf: 'Olympus', om5: 'Olympus',
  rw2: 'Panasonic',
  dng: 'Adobe DNG',
  rwl: 'Leica', raw: 'Leica',
  x3f: 'Sigma',
  pef: 'Pentax',
  mrw: 'Minolta',
  '3fr': 'Hasselblad', fff: 'Hasselblad',
  iiq: 'Phase One',
};
