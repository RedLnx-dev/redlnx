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

// The built-in styles' covers: Daniele Di Egidio's photographs, bundled in
// assets/style-covers (see NOTICE) as WebP, 2048 px on the long side. The
// built-ins carry no cover of their own (StyleProfile::builtin), so they are
// matched by name. `position` (CSS object-position) serves both crops of a
// 3:2 photo: the wide hero keeps about a third of its height, so only the Y
// counts there; a square tile keeps two thirds of its width, so only the X.
const CREDIT = '© Daniele Di Egidio';
const COVERS = {
  'Concert Pro': { file: 'concert-pro', position: '52% 50%' },
  'Wedding Classic': { file: 'wedding-classic', position: '55% 60%' },
  'Event Standard': { file: 'event-standard', position: '50% 50%' },
  'Landscape Natural': { file: 'landscape-natural', position: '62% 48%' },
  'Portrait Soft': { file: 'portrait-soft', position: '66% 15%' },
  'Street Documentary': { file: 'street-documentary', position: '88% 75%' },
  Travel: { file: 'travel', position: '82% 66%' },
  Nostalgic: { file: 'nostalgic', position: '25% 45%' },
  Food: { file: 'food', position: '62% 25%' },
};

/// The bundled cover of a built-in style, or null.
export function builtinCover(style) {
  const cover = style?.is_builtin ? COVERS[style.name] : null;
  return cover ? { src: `./assets/style-covers/${cover.file}.webp`, position: cover.position, credit: CREDIT } : null;
}
