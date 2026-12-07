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

// Persisted "touched last" list for the console cards. Two localStorage slots
// per store, the latest entry and a history deduped by identity, because the
// console island and the shell are separate bundles. Without a history slot
// the latest slot stands in, so one card still shows.

export function createRecentStore(key, identity, limit = 8) {
  const historyKey = `${key}.history`;

  function readSlot(name) {
    try {
      return JSON.parse(localStorage.getItem(name));
    } catch (_) {
      return null;
    }
  }

  function readLatest() {
    const value = readSlot(key);
    return value && identity(value) ? value : null;
  }

  function readHistory() {
    const value = readSlot(historyKey);
    if (Array.isArray(value)) return value.filter((item) => item && identity(item));
    const latest = readLatest();
    return latest ? [latest] : [];
  }

  function record(entry) {
    if (!entry || !identity(entry)) return;
    const stamped = { ...entry, ts: Date.now() };
    const history = [
      stamped,
      ...readHistory().filter((item) => identity(item) !== identity(stamped)),
    ].slice(0, limit);
    try {
      localStorage.setItem(key, JSON.stringify(stamped));
      localStorage.setItem(historyKey, JSON.stringify(history));
    } catch (_) {
      return;
    }
  }

  return { record, readLatest, readHistory };
}
