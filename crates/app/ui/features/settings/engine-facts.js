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

const ABSENT = {
  ready: false,
  selectable: false,
  tone: 'absent',
  labelKey: 'engine.unavailable',
  reason: null,
};

export function engineFacts(entry) {
  if (!entry) return { ...ABSENT };

  const selectable = entry.probeState === 'registered'
    || Boolean(entry.installed)
    || Boolean(entry.pendingRestart);

  if (entry.probeState === 'registered') {
    if (entry.engine === 'ncnn-vulkan') {
      return { ready: true, selectable, tone: 'loaded', labelKey: 'engine.ready', reason: null };
    }
    return entry.observedConsumers?.length
      ? { ready: true, selectable, tone: 'inUse', labelKey: 'engine.inUse', reason: null }
      : { ready: true, selectable, tone: 'loaded', labelKey: 'engine.providerLoaded', reason: null };
  }
  // A runtime that lost files is why its provider is refused: Repair is the fix.
  if (entry.damaged) {
    return { ready: false, selectable, tone: 'damaged', labelKey: 'engine.incomplete', reason: null };
  }
  if (entry.probeState === 'rejected') {
    return {
      ready: false,
      selectable,
      tone: 'rejected',
      labelKey: 'engine.unavailableSession',
      reason: entry.rejectReason || null,
    };
  }
  if (entry.loadedCore) {
    return { ready: false, selectable, tone: 'checking', labelKey: 'engine.checkingWarmup', reason: null };
  }
  if (entry.pendingRestart) {
    return { ready: false, selectable, tone: 'restart', labelKey: 'engine.restartRequired', reason: null };
  }
  // On disk, not in this session: another engine's core is loaded, or no model
  // has asked for it yet.
  if (entry.installed) {
    return { ready: false, selectable, tone: 'installed', labelKey: 'engine.installed', reason: null };
  }
  return { ready: false, selectable, tone: 'absent', labelKey: 'engine.installRuntime', reason: null };
}
