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

// The reactive queue ToastHost renders. Vanilla callers reach it through
// shared/toast.js and the `redlnx:toast` event. Ids are a local counter, not
// Date.now()/random, so resume/replay stays stable.
let nextId = 0;

// The error toasts' action, for the surfaces that offer it too.
export { openLogsFolder } from '../../shared/toast.js';

export const toasts = $state([]);
const timers = new Map();

// A timed toast closes `duration` ms after it last showed; null keeps it until
// acted on or dismissed.
function arm(id, duration) {
  window.clearTimeout(timers.get(id));
  timers.delete(id);
  if (duration != null) timers.set(id, window.setTimeout(() => dismissToast(id), duration));
}

// The same words again (a failure repeated photo after photo) count on the
// entry already showing instead of stacking a new one. A toast with its own
// action merges only into one with the same action, or when both stay: an
// undo for another batch keeps its own entry.
export function pushToast({ tone = 'info', title = '', message = '', duration = 5000, action, onaction } = {}) {
  const same = toasts.find((toast) => toast.tone === tone && toast.title === title && toast.message === message &&
    (toast.onaction === onaction || (toast.duration == null && duration == null)));
  if (same) {
    same.count += 1;
    if (duration == null) same.duration = null;
    arm(same.id, same.duration);
    return same.id;
  }
  const id = (nextId += 1);
  toasts.push({ id, tone, title, message, duration, action, onaction, count: 1 });
  arm(id, duration);
  return id;
}

export function dismissToast(id) {
  arm(id, null);
  const index = toasts.findIndex((toast) => toast.id === id);
  if (index >= 0) toasts.splice(index, 1);
}
