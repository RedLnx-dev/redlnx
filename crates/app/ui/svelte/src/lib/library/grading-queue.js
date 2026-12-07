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

// Keep writes ordered per photo while publishing every gesture immediately.
export function createGradingQueue({ keyOf, apply, save, publish }) {
  const entries = new Map();

  function reflect(entry) {
    publish(entry.pending.reduce((asset, task) => apply(asset, task.change), entry.saved));
  }

  async function drain(key, entry) {
    while (entry.pending.length) {
      const task = entry.pending[0];
      try {
        await save(entry.saved, task.change);
        entry.saved = apply(entry.saved, task.change);
        task.resolve();
      } catch (error) {
        task.reject(error);
      }
      entry.pending.shift();
      reflect(entry);
    }
    entries.delete(key);
  }

  return (asset, change) => {
    const key = keyOf(asset);
    let entry = entries.get(key);
    const fresh = !entry;
    if (fresh) {
      entry = { saved: asset, pending: [] };
      entries.set(key, entry);
    }
    const promise = new Promise((resolve, reject) => {
      entry.pending.push({ change, resolve, reject });
    });
    reflect(entry);
    if (fresh) void drain(key, entry);
    return promise;
  };
}
