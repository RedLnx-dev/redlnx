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

// Selectors over the vanilla store; the comparator gates emissions, since
// Svelte treats an object-returning selector as changed on every notify. No
// vanilla imports: `store-bridge.js` resolves only from the dist layout.

/// Readable over `selector(state)`.
///
/// Emits the current value, then only values the comparator calls different.
/// Pass a comparator for a slice rebuilt on every notify.
export function createSelector(subscribe, selector, equals = Object.is) {
  return {
    subscribe(run) {
      let primed = false;
      let previous;
      return subscribe((state) => {
        const next = selector(state);
        if (primed && equals(previous, next)) return;
        primed = true;
        previous = next;
        run(next);
      });
    },
  };
}

/// Writable bound to a slice: same gating as `createSelector`, and `set`/
/// `update` route through the real dispatcher — never a parallel setter.
export function createWritable(subscribe, getState, select, dispatch, equals = Object.is) {
  return {
    subscribe: createSelector(subscribe, select, equals).subscribe,
    set: (value) => dispatch(value),
    update: (fn) => dispatch(fn(select(getState()))),
  };
}
