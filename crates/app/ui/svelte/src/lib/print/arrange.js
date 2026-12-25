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

// Packs prints on as few pages as their sizes allow.

const EPSILON = 0.01;
const contains = (outer, inner) =>
  inner.x >= outer.x - EPSILON &&
  inner.y >= outer.y - EPSILON &&
  inner.x + inner.width <= outer.x + outer.width + EPSILON &&
  inner.y + inner.height <= outer.y + outer.height + EPSILON;

export const overlap = (one, other) =>
  one.x < other.x + other.width - EPSILON &&
  other.x < one.x + one.width - EPSILON &&
  one.y < other.y + other.height - EPSILON &&
  other.y < one.y + one.height - EPSILON;

// What is left of `space` around `used`: up to four rectangles, overlapping
// each other, each as large as it can be.
function around(space, used) {
  if (!overlap(space, used)) return [space];
  const right = space.x + space.width;
  const bottom = space.y + space.height;
  return [
    { ...space, width: used.x - space.x },
    { ...space, x: used.x + used.width, width: right - used.x - used.width },
    { ...space, height: used.y - space.y },
    { ...space, y: used.y + used.height, height: bottom - used.y - used.height },
  ].filter(({ width, height }) => width > EPSILON && height > EPSILON);
}

function bestPlace(spaces, { width, height }) {
  let best = null;
  for (const space of spaces) {
    for (const [across, down] of width === height ? [[width, height]] : [[width, height], [height, width]]) {
      const spare = [space.width - across, space.height - down];
      if (Math.min(...spare) < -EPSILON) continue;
      const score = Math.min(...spare) * 1e4 + Math.max(...spare);
      if (!best || score < best.score - EPSILON) best = { score, x: space.x, y: space.y, width: across, height: down };
    }
  }
  return best;
}

/// Places every `print` ({ width, height, ... }) inside `area`, `gap` apart,
/// the largest first, on a new page when one is full. A print lies on its side
/// when it packs better so; one larger than the area is left out.
export function arrange(prints, area, gap) {
  const pages = [];
  const placed = [];
  const largestFirst = [...prints].sort((one, other) => other.width * other.height - one.width * one.height);
  for (const print of largestFirst) {
    const size = { width: print.width + gap, height: print.height + gap };
    let page = pages.findIndex((spaces) => bestPlace(spaces, size));
    if (page < 0) {
      // The gap past the last print of a row may hang over the edge.
      const empty = [{ ...area, width: area.width + gap, height: area.height + gap }];
      if (!bestPlace(empty, size)) continue;
      page = pages.push(empty) - 1;
    }
    const spot = bestPlace(pages[page], size);
    const spaces = pages[page].flatMap((space) => around(space, spot));
    pages[page] = spaces.filter(
      (space, index) => !spaces.some((other, at) => at !== index && contains(other, space) && (at < index || !contains(space, other))),
    );
    placed.push({
      ...print,
      page,
      x: spot.x,
      y: spot.y,
      width: spot.width - gap,
      height: spot.height - gap,
    });
  }
  return placed;
}
