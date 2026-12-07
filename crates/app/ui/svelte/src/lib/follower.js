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

/// Latest wins, one request in flight; a result still lands while newer
/// input waits, so a drag keeps moving instead of waiting for its end.
///
/// `want(key, input)` asks for `load(input)`; an empty key cancels what is
/// queued. `land(value, job, latest, error)` receives every result, `latest`
/// telling whether its key is still the wanted one.
export function follower(load, land) {
  let busy = false;
  let queued = null;
  let wanted = '';
  const run = async (job) => {
    busy = true;
    try {
      const value = await load(job.input);
      land(value, job, job.key === wanted);
    } catch (error) {
      if (job.key === wanted) land(null, job, true, error);
    } finally {
      busy = false;
      const next = queued;
      queued = null;
      if (next) void run(next);
    }
  };
  const want = (key, input) => {
    wanted = key;
    if (!key) {
      queued = null;
      return;
    }
    if (busy) queued = { key, input };
    else void run({ key, input });
  };
  want.current = () => wanted;
  return want;
}
