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

// Natural cubic spline, mirrored by redlnx-render::spline. Flat extrapolation
// preserves movable endpoints; bounding the output controls cubic overshoot.
export function createPointCurve(points) {
  const n = points.length;
  if (n < 2) return (x) => points[0]?.output ?? x;
  const xs = points.map((p) => p.input);
  const ys = points.map((p) => p.output);
  if (xs[0] <= 1e-4 && xs[n - 1] >= 1 - 1e-4
    && points.every((p) => Math.abs(p.input - p.output) <= 1e-4)) return (x) => x;
  const second = new Array(n).fill(0);
  const rhs = new Array(n).fill(0);
  for (let i = 1; i < n - 1; i++) {
    const a = xs[i] - xs[i - 1];
    const b = xs[i + 1] - xs[i];
    const fraction = a / (a + b);
    const pivot = fraction * second[i - 1] + 2;
    second[i] = (fraction - 1) / pivot;
    const delta = (ys[i + 1] - ys[i]) / b - (ys[i] - ys[i - 1]) / a;
    rhs[i] = (6 * delta / (a + b) - fraction * rhs[i - 1]) / pivot;
  }
  for (let i = n - 2; i >= 0; i--) second[i] = second[i] * second[i + 1] + rhs[i];
  return (x) => {
    if (x <= xs[0]) return ys[0];
    if (x >= xs[n - 1]) return ys[n - 1];
    let i = 0;
    while (i < n - 2 && x > xs[i + 1]) i++;
    const h = xs[i + 1] - xs[i];
    const a = (xs[i + 1] - x) / h;
    const b = 1 - a;
    const y = a * ys[i] + b * ys[i + 1]
      + ((a ** 3 - a) * second[i] + (b ** 3 - b) * second[i + 1]) * h * h / 6;
    return Math.max(0, Math.min(1, y));
  };
}
