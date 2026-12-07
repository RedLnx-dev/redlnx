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

export const GESTURE_STALE_MS = 8000;

export function createDevelopAutosaveController({
  delay = 1000,
  gestureStaleMs = GESTURE_STALE_MS,
  getSnapshot,
  persist,
  onError = () => {},
  now = () => Date.now(),
  setTimer = globalThis.setTimeout,
  clearTimer = globalThis.clearTimeout,
}) {
  let timer = null;
  let pending = false;
  let edits = 0;
  let inFlight = null;
  let lastResult = null;
  // Snapshots taken at a barrier or settle, waiting for their write, the newest
  // per photo. A snapshot is taken when its save is asked for, never after the
  // save in flight: by then the store may hold another photo.
  let queue = [];
  const pointers = new Map();

  function activeGestures() {
    const staleBefore = now() - gestureStaleMs;
    for (const [pointerId, startedAt] of pointers) {
      if (startedAt <= staleBefore) pointers.delete(pointerId);
    }
    return pointers.size;
  }

  function clearScheduled() {
    if (timer !== null) clearTimer(timer);
    timer = null;
  }

  function schedule() {
    clearScheduled();
    if (!pending || !getSnapshot()) return;
    timer = setTimer(() => {
      timer = null;
      if (activeGestures() > 0) {
        schedule();
        return;
      }
      void flush({ once: true }).catch(onError);
    }, delay);
  }

  function noteEdit() {
    edits += 1;
    pending = Boolean(getSnapshot());
    schedule();
  }

  function markClean() {
    pending = false;
    clearScheduled();
  }

  function samePhoto(a, b) {
    return a.photoPath === b.photoPath && a.activeVariantId === b.activeVariantId;
  }

  // The pending edit's snapshot joins the queue, replacing an older one of the
  // same photo.
  function take() {
    if (!pending || activeGestures() > 0) return;
    pending = false;
    const snapshot = getSnapshot();
    if (!snapshot) return;
    queue = queue.filter((queued) => !samePhoto(queued, snapshot));
    queue.push(snapshot);
  }

  function beginGesture(pointerId) {
    pointers.set(pointerId, now());
    clearScheduled();
  }

  function endGesture(pointerId) {
    pointers.delete(pointerId);
    if (activeGestures() === 0) schedule();
  }

  function releaseGestures() {
    if (pointers.size === 0) return;
    pointers.clear();
    schedule();
  }

  // The idle timer saves once: an edit made during that save already armed
  // its own quiet second. Barriers (photo or section change, close, Save)
  // drain until nothing is left.
  async function drain(once) {
    while (queue.length) {
      const snapshot = queue.shift();
      const seen = edits;
      try {
        lastResult = await persist(snapshot);
      } catch (error) {
        if (!queue.some((queued) => samePhoto(queued, snapshot))) queue.unshift(snapshot);
        throw error;
      }
      // Only an edit made while this snapshot was written is unsaved; it
      // belongs to the photo on screen now.
      if (edits !== seen) take();
      if (once) break;
    }
    return lastResult;
  }

  async function flush({ force = false, once = false } = {}) {
    clearScheduled();
    if (force) pending = Boolean(getSnapshot());
    take();
    if (inFlight) {
      await inFlight;
      return queue.length || pending ? flush({ once }) : lastResult;
    }
    if (!queue.length) return lastResult;
    const task = drain(once);
    inFlight = task;
    try {
      return await task;
    } finally {
      if (inFlight === task) inFlight = null;
    }
  }

  return {
    beginGesture,
    endGesture,
    flush,
    hasPending: () => pending || queue.length > 0 || Boolean(inFlight),
    markClean,
    noteEdit,
    releaseGestures,
  };
}
