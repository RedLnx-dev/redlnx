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

// Composition guides drawn inside the crop box, in a unit square: the caller
// stretches them to the real box, so every shape that depends on the box
// proportions takes `aspect` (width / height) and returns unit coordinates.
// One source for both the overlay and the picker icons, so they match.

const PHI = 1.618033988749895;
const INV_PHI = 1 / PHI;

export const CROP_GUIDES = [
  'none',
  'thirds',
  'grid',
  'diagonal',
  'golden',
  'triangle',
  'spiral',
];

export function nextGuide(key) {
  const at = CROP_GUIDES.indexOf(key);
  return CROP_GUIDES[(at < 0 ? 0 : at + 1) % CROP_GUIDES.length];
}

// { lines: [[x1, y1, x2, y2], …], paths: ['M…'] } in a 0..1 box.
export function guideFigure(key, aspect = 1) {
  switch (key) {
    case 'thirds':
      return { lines: bars([1 / 3, 2 / 3]), paths: [] };
    case 'grid':
      return { lines: bars([0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875]), paths: [] };
    case 'diagonal':
      return { lines: [[0, 0, 1, 1], [1, 0, 0, 1]], paths: [] };
    case 'golden':
      return { lines: bars([1 - INV_PHI, INV_PHI]), paths: [] };
    case 'triangle':
      return { lines: goldenTriangle(aspect), paths: [] };
    case 'spiral':
      return { lines: [], paths: [spiralPath()] };
    default:
      return { lines: [], paths: [] };
  }
}

function bars(stops) {
  return [
    ...stops.map((s) => [s, 0, s, 1]),
    ...stops.map((s) => [0, s, 1, s]),
  ];
}

// Reciprocal diagonals: the main diagonal plus the perpendicular dropped on it
// from each of the other two corners. The feet are exact for the box's real
// proportions, so the three lines stay square once the unit box is stretched.
function goldenTriangle(aspect) {
  const a = aspect > 0 ? aspect : 1;
  const near = (a * a) / (a * a + 1);
  const far = 1 - near;
  return [
    [0, 0, 1, 1],
    [1, 0, near, near],
    [0, 1, far, far],
  ];
}

// Fibonacci spiral: cut a square off the golden rectangle, draw the quarter arc
// whose centre is the square corner that keeps the chain tangent, recurse on
// what is left. Built on a 1 x 1/PHI rectangle and scaled onto the unit box, so
// the arcs come out as ellipses with ry = rx * PHI.
function spiralPath(steps = 12) {
  let x0 = 0;
  let y0 = 0;
  let x1 = 1;
  let y1 = INV_PHI;
  const at = (x, y) => `${round(x)} ${round(y * PHI)}`;
  let d = '';
  for (let i = 0; i < steps; i += 1) {
    const w = x1 - x0;
    const h = y1 - y0;
    const s = Math.min(w, h);
    if (!(s > 1e-4)) break;
    const side = i % 4;
    let from;
    let to;
    if (side === 0) {
      from = [x0, y0];
      to = [x0 + s, y0 + s];
      x0 += s;
    } else if (side === 1) {
      from = [x0, y1];
      to = [x1, y1 - s];
      y1 -= s;
    } else if (side === 2) {
      from = [x1, y0 + s];
      to = [x1 - s, y0];
      x1 -= s;
    } else {
      from = [x1, y0];
      to = [x0, y0 + s];
      y0 += s;
    }
    if (!d) d = `M ${at(from[0], from[1])}`;
    d += ` A ${round(s)} ${round(s * PHI)} 0 0 0 ${at(to[0], to[1])}`;
  }
  return d;
}

function round(v) {
  return Math.round(v * 10000) / 10000;
}
