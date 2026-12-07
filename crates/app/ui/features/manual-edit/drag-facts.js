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

export const pointerKey = (event) => event?.pointerId ?? 'pointer';

export function createDragFacts() {
  let open = [];

  return {
    begin(key, field, declared = false) {
      open = [
        ...open.filter((gesture) => gesture.key !== key),
        { key, field: field ?? '', declared },
      ];
    },
    end(key) {
      const next = open.filter((gesture) => gesture.key !== key);
      if (next.length === open.length) return false;
      open = next;
      return true;
    },
    endAll() {
      if (!open.length) return false;
      open = [];
      return true;
    },
    active() {
      return open.length > 0;
    },
    declared(key) {
      return open.some((gesture) => gesture.key === key && gesture.declared);
    },
    field() {
      return open.length ? open[open.length - 1].field : null;
    },
  };
}
