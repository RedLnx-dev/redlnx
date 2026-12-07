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

// Motion presets in the lab's JSON v2 format ({ version, effectId, settings }), one per effect the
// app uses. A preset exported from the lab replaces its file here as it is. The spinner's loaders
// (spinarc, spindots) stay as files for tools/motion_loops, which records them.
import dialorbit from './presets/dialorbit.json';
import fingerprint from './presets/fingerprint.json';
import logopixel from './presets/logopixel.json';
import wordglitch from './presets/wordglitch.json';
import xferpile from './presets/xferpile.json';
import xferscene from './presets/xferscene.json';
import xferstream from './presets/xferstream.json';
import xferteleport from './presets/xferteleport.json';
import zeroroll from './presets/zeroroll.json';
import zerosignal from './presets/zerosignal.json';

export const presets = { dialorbit, fingerprint, logopixel, wordglitch, xferpile, xferscene, xferstream, xferteleport, zeroroll, zerosignal };
