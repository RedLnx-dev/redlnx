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

const menu = $state({ open: false, x: 0, y: 0, rows: [] });

export const contextMenu = menu;

export function menuRows(groups) {
  const source = Array.isArray(groups) ? groups : [groups];
  const filled = source
    .map((group) => (Array.isArray(group) ? group.filter(Boolean) : group ? [group] : []))
    .filter((group) => group.length);
  return filled.flatMap((group, index) => (index ? [{ separator: true }, ...group] : group));
}

function pointFrom(event) {
  if (event.clientX || event.clientY) return { x: event.clientX, y: event.clientY };
  const anchor = event.currentTarget ?? event.target;
  const box = anchor?.getBoundingClientRect?.();
  return box ? { x: box.left, y: box.bottom } : { x: 0, y: 0 };
}

export function openContextMenu(event, groups) {
  const rows = menuRows(groups);
  if (!rows.length) return false;
  event.preventDefault();
  event.stopPropagation();
  const point = pointFrom(event);
  menu.rows = rows;
  menu.x = point.x;
  menu.y = point.y;
  menu.open = true;
  return true;
}

export function closeContextMenu() {
  menu.open = false;
  menu.rows = [];
}

export function contextTarget(node, build) {
  let make = build;
  const onContextMenu = (event) => {
    if (make) openContextMenu(event, make(event));
  };
  node.addEventListener('contextmenu', onContextMenu);
  return {
    update(next) {
      make = next;
    },
    destroy() {
      node.removeEventListener('contextmenu', onContextMenu);
    },
  };
}
