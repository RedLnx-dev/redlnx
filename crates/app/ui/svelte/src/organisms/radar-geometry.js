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

// Radar geometry for ToneFingerprintRadar, side-effect free.
//
// An N-axis radar laid out on a viewBox of side `size`, centred, with axis 0
// pointing straight up and the rest spaced clockwise. A value in [0,1] maps to a
// radius in [0, R]; the neutral ring sits at `neutral` of full radius.

const TAU = Math.PI * 2;

// Unit direction of axis `i` of `n`, axis 0 = up (−Y), clockwise.
const dir = (i, n) => {
  const a = -Math.PI / 2 + (TAU * i) / n;
  return [Math.cos(a), Math.sin(a)];
};

// Point at fraction `f` (0..1) of the full radius along axis `i`.
const point = (i, n, f, cx, cy, r) => {
  const [dx, dy] = dir(i, n);
  return [cx + dx * f * r, cy + dy * f * r];
};

const toPath = (pts) => pts.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(' ');

// Everything the radar needs to render, derived from the axes + their values.
// `axes`: [{ label, value }] with value in [0,1]. `rings`: fractional radii of
// the background grid (outermost first). Returns rounded, render-ready geometry.
export function radarGeometry(axes, { size = 200, padding = 20, neutral = 0.5, rings = [1, 0.75, 0.5, 0.25] } = {}) {
  const n = axes.length;
  const c = size / 2;
  const r = c - padding;

  const ring = (f) => toPath(Array.from({ length: n }, (_, i) => point(i, n, f, c, c, r)));
  const data = axes.map((a) => a.value);

  return {
    size,
    center: c,
    grid: rings.map(ring),
    spokes: Array.from({ length: n }, (_, i) => point(i, n, 1, c, c, r)),
    neutral: ring(neutral),
    polygon: toPath(data.map((v, i) => point(i, n, v, c, c, r))),
    dots: data.map((v, i) => point(i, n, v, c, c, r)),
    labels: axes.map((a, i) => {
      const [x, y] = point(i, n, 1.12, c, c, r);
      return { text: a.label, x: x.toFixed(0), y: y.toFixed(0) };
    }),
  };
}
