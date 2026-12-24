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

// The capture time of a photo is the clock of its camera: the file carries no
// zone, so the catalog stores it labelled UTC. It is read and shown as it is,
// never converted to the zone of the machine.

const AS_STORED = { timeZone: 'UTC' };

export const formatWallClock = (ts) => new Date(ts).toLocaleString(undefined, AS_STORED);

export const formatWallClockTime = (ts) => new Date(ts).toLocaleTimeString(undefined, AS_STORED);

export const formatWallClockDay = (ts, locale, format) =>
  new Date(ts).toLocaleDateString(locale, { ...format, ...AS_STORED });

/// `YYYY-MM-DD`, to group photos by the day written in the file.
export const wallClockDay = (ts) => new Date(ts).toISOString().slice(0, 10);

/// The value of a `datetime-local` input holding the clock of the file.
export const toWallClockInput = (ts) => new Date(ts).toISOString().slice(0, 19);

/// Seconds from a stored capture time to a `datetime-local` value.
export const shiftToWallClockInput = (ts, input) =>
  Math.round((Date.parse(`${input}Z`) - new Date(ts).getTime()) / 1000);
