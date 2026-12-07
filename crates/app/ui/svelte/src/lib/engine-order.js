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

const normalizedIds = (values) => [...new Set(
  (Array.isArray(values) ? values : [])
    .map((value) => String(value || '').trim().toLowerCase())
    .filter(Boolean),
)];

export function completeEngineOrder(priority, visible) {
  const allowed = normalizedIds(visible).filter((engine) => engine !== 'cpu');
  const ordered = normalizedIds(priority).filter((engine) => engine !== 'cpu' && allowed.includes(engine));
  for (const engine of allowed) {
    if (!ordered.includes(engine)) ordered.push(engine);
  }
  return [...ordered, 'cpu'];
}

export function insertionIndexAt(position, midpoints) {
  if (!Array.isArray(midpoints) || !Number.isFinite(position)) return null;
  let index = 0;
  for (const midpoint of midpoints) {
    if (position > midpoint) index += 1;
  }
  return index;
}

export function reorderByInsertion(priority, engine, insertionIndex, visible) {
  const order = completeEngineOrder(priority, visible);
  if (engine === 'cpu' || !Number.isInteger(insertionIndex)) return order;
  const movable = order.filter((item) => item !== 'cpu');
  const from = movable.indexOf(engine);
  if (from < 0) return order;
  const clamped = Math.max(0, Math.min(movable.length, insertionIndex));
  const to = clamped > from ? clamped - 1 : clamped;
  if (to === from) return order;
  movable.splice(from, 1);
  movable.splice(to, 0, engine);
  return [...movable, 'cpu'];
}

export function stepEnginePriority(priority, engine, delta, visible) {
  const order = completeEngineOrder(priority, visible);
  if (engine === 'cpu') return order;
  const movable = order.filter((item) => item !== 'cpu');
  const from = movable.indexOf(engine);
  const to = Math.max(0, Math.min(movable.length - 1, from + delta));
  if (from < 0 || from === to) return order;
  movable.splice(from, 1);
  movable.splice(to, 0, engine);
  return [...movable, 'cpu'];
}
