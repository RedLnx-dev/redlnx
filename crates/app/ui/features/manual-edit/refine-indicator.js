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

// Single footer owner for quality refines: coverage (visible rect or whole
// photo, tier) while running and what reached the screen. A pass landing
// within `delayMs` is not announced.

export const REFINE_INDICATOR_DELAY_MS = 250;

export function refineWorkingKey({ region, native }) {
  if (region) return native ? 'manualEdit.zoom.renderingVisibleFull' : 'manualEdit.zoom.renderingVisible';
  return native ? 'manualEdit.zoom.renderingFull' : 'manualEdit.zoom.renderingSharper';
}

// Only native pixels are worth a closing line; an intermediate tier is the
// ordinary preview and the footer simply goes quiet.
export function refineDoneKey({ region, native }) {
  if (!native) return null;
  return region ? 'manualEdit.zoom.visibleFullReady' : 'manualEdit.zoom.fullReady';
}

export function createRefineIndicator({
  working,
  done,
  clear,
  delayMs = REFINE_INDICATOR_DELAY_MS,
  schedule = (callback, ms) => setTimeout(callback, ms),
  cancel = (handle) => clearTimeout(handle),
}) {
  // `pending` is the announced pass; `awaiting` an explicit ask whose pass has
  // not been announced yet; `shown` whether the footer currently says so.
  let pending = null;
  let awaiting = false;
  let shown = false;
  let timer = null;

  function stopTimer() {
    if (timer !== null) cancel(timer);
    timer = null;
  }

  function show(facts) {
    shown = true;
    working(refineWorkingKey(facts));
  }

  function finish(facts) {
    stopTimer();
    const wasShown = shown;
    pending = null;
    awaiting = false;
    shown = false;
    if (!wasShown) return;
    const key = facts ? refineDoneKey(facts) : null;
    if (key) done(key);
    else clear();
  }

  return {
    // The user asked for native pixels (zoom to 1:1): said at once, since the
    // click itself is the gesture waiting for an answer.
    request() {
      stopTimer();
      pending = null;
      awaiting = true;
      show({ region: false, native: true });
    },
    // The backend reached a quality pass of the edit on screen.
    start({ generation, region = false, native = false }) {
      stopTimer();
      pending = { generation, region: !!region, native: !!native };
      awaiting = false;
      if (shown) {
        show(pending);
        return;
      }
      const facts = pending;
      timer = schedule(() => {
        timer = null;
        if (pending === facts) show(facts);
      }, delayMs);
    },
    // A frame reached the screen. Only the announced pass or a newer frame
    // closes it; the interactive frame painted before it does not.
    settle({ generation, region = false, native = false, provisional = false }) {
      if (provisional) return;
      const facts = { region: !!region, native: !!native };
      if (pending) {
        if (generation >= pending.generation) finish(facts);
        return;
      }
      if (!awaiting) return;
      if (facts.native) {
        finish(facts);
        return;
      }
      // Interactive frame of an explicit ask: keep the line for the native
      // pass about to be announced; none within the window means the screen
      // is covered and the line goes.
      stopTimer();
      timer = schedule(() => {
        timer = null;
        if (awaiting && !pending) finish(null);
      }, delayMs);
    },
    // The render failed: returns whether the footer was speaking for it, so
    // the caller can replace the line with the error.
    fail() {
      const wasShown = shown;
      stopTimer();
      pending = null;
      awaiting = false;
      shown = false;
      return wasShown;
    },
    // Photo swap or teardown: nothing of the previous session stays on screen.
    reset() {
      finish(null);
    },
    active() {
      return pending !== null || awaiting;
    },
  };
}
