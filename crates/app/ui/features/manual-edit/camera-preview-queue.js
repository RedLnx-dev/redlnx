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

export function createCameraPreviewQueue(load) {
  let inFlight = false;
  let pending = null;
  let started = 0;
  let superseded = 0;
  let completed = 0;

  function supersede(entry) {
    superseded += 1;
    entry.settle({ bytes: null, superseded: true, error: null });
  }

  function finish(entry, bytes, error) {
    inFlight = false;
    if (pending) {
      const next = pending;
      pending = null;
      supersede(entry);
      start(next);
      return;
    }
    if (!error) completed += 1;
    entry.settle({ bytes, superseded: false, error });
  }

  function start(entry) {
    inFlight = true;
    started += 1;
    let running;
    try {
      running = Promise.resolve(load(entry.path));
    } catch (error) {
      finish(entry, null, error);
      return;
    }
    running.then(
      (bytes) => finish(entry, bytes ?? null, null),
      (error) => finish(entry, null, error)
    );
  }

  return {
    request(path) {
      return new Promise((resolve) => {
        const entry = { path, settle: resolve };
        if (!inFlight) {
          start(entry);
          return;
        }
        if (pending) supersede(pending);
        pending = entry;
      });
    },
    counters() {
      return { started, superseded, completed };
    },
  };
}
