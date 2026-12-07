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

// Layout of the RedLnx logo textures the shaders sample (see glsl.js). The artwork comes from the
// official Illustrator exports in the motion lab (mark.js there); the app carries only the textures
// rasterised from it, in assets/motion (see logoTextures in motion-gl.js).

// Horizontal logo, one entry per animatable part, in texture channel order. `red` parts take the
// chosen colour, the others stay white; `centre` is the pivot in viewBox units. The viewBox is the
// tight box around the artwork.
export const WORD_VIEWBOX = [19.0, 21.0, 795.5, 183.5];
export const WORD_PARTS = [
  { name: 'star', red: true, centre: [95.9, 146.4] },
  { name: 'lynx', red: false, centre: [118, 113] },
  { name: 'R', red: true, centre: [259.0, 141.7] },
  { name: 'E', red: true, centre: [358.0, 141.7] },
  { name: 'D', red: true, centre: [459.0, 141.7] },
  { name: 'L', red: false, centre: [553.7, 141.7] },
  { name: 'N', red: false, centre: [649.5, 141.7] },
  { name: 'X', red: false, centre: [759.4, 141.7] },
];

// Wordmark texture layout: 1024x256, the logo scaled to fit 88% of it, centred.
export const WORD_TEX = [1024, 256];
// Distance fields: the pictogram's at 1024 px (same layout as its colour texture); the wordmark's
// at WORD_TEX. Stored in 8 bits, SDF_RANGE texels either side of the outline.
export const MARK_SDF_PX = 1024;
export const SDF_RANGE = 64;
const wordScale = Math.min((WORD_TEX[0] * 0.88) / WORD_VIEWBOX[2], (WORD_TEX[1] * 0.88) / WORD_VIEWBOX[3]);
const wordOffset = [(WORD_TEX[0] - WORD_VIEWBOX[2] * wordScale) / 2, (WORD_TEX[1] - WORD_VIEWBOX[3] * wordScale) / 2];
/// viewBox point -> texture uv.
export function wordUV([x, y]) {
  return [(wordOffset[0] + (x - WORD_VIEWBOX[0]) * wordScale) / WORD_TEX[0], (wordOffset[1] + (y - WORD_VIEWBOX[1]) * wordScale) / WORD_TEX[1]];
}
