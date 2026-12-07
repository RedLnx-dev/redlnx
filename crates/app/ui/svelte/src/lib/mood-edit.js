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

// The Mood controls' positions as the engine reads them (`MoodPositions`,
// snake_case), and the queue that previews the big photo while one is dragged.

export const ZERO_POSITIONS = Object.freeze({
  brightness: 0,
  contrast: 0,
  color: 0,
  presence: 0,
  recovery: 0,
  rose_x: 0,
  rose_y: 0,
  shadows: [0, 0],
  midtones: [0, 0],
  highlights: [0, 0],
  global: [0, 0],
  warmth: 0,
  tint: 0,
});

function combine(left, right, sign) {
  return Object.fromEntries(
    Object.entries(ZERO_POSITIONS).map(([key, zero]) => [
      key,
      Array.isArray(zero)
        ? zero.map((_, axis) => (left?.[key]?.[axis] ?? 0) + sign * (right?.[key]?.[axis] ?? 0))
        : (left?.[key] ?? 0) + sign * (right?.[key] ?? 0),
    ]),
  );
}

export const subtractPositions = (left, right) => combine(left, right, -1);

/// One preview in flight, the latest waiting: a drag samples faster than a
/// preview round trip, and only where the control is now matters.
export function createPreviewQueue(run) {
  let waiting = null;
  let draining = null;

  async function drain() {
    while (waiting) {
      const job = waiting;
      waiting = null;
      await run(job);
    }
    draining = null;
  }

  return {
    push(job) {
      waiting = job;
      draining ??= drain();
    },
    settled: () => draining ?? Promise.resolve(),
  };
}
