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

export const FRAME_ENVELOPE_VERSION = 1;

const MAGIC = [0x52, 0x4c, 0x58, 0x46];
const PREFIX_LENGTH = 16;

export function parseFrameEnvelope(buffer) {
  if (!(buffer instanceof ArrayBuffer)) {
    throw new Error('frame envelope is not an ArrayBuffer');
  }
  if (buffer.byteLength < PREFIX_LENGTH) {
    throw new Error('frame envelope shorter than its prefix');
  }
  const view = new DataView(buffer);
  for (let i = 0; i < MAGIC.length; i += 1) {
    if (view.getUint8(i) !== MAGIC[i]) throw new Error('frame envelope magic mismatch');
  }
  const version = view.getUint16(4, true);
  if (version !== FRAME_ENVELOPE_VERSION) {
    throw new Error(`unsupported frame envelope version ${version}`);
  }
  const headerLength = view.getUint32(8, true);
  const bodyLength = view.getUint32(12, true);
  if (!bodyLength) throw new Error('frame envelope carries an empty body');
  const headerEnd = PREFIX_LENGTH + headerLength;
  const bodyEnd = headerEnd + bodyLength;
  if (buffer.byteLength < bodyEnd) throw new Error('frame envelope truncated');

  let header;
  try {
    header = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, PREFIX_LENGTH, headerLength)));
  } catch (_) {
    throw new Error('frame envelope header is not valid JSON');
  }
  if (typeof header?.photoId !== 'string' || typeof header?.generation !== 'number') {
    throw new Error('frame envelope header is missing its identity');
  }
  return {
    photoId: header.photoId,
    generation: header.generation,
    fullRes: !!header.fullRes,
    maxDim: header.maxDim ?? null,
    routingReason: typeof header.routingReason === 'string' ? header.routingReason : null,
    nrPending: !!header.nrPending,
    provisional: !!header.provisional,
    bytes: new Uint8Array(buffer, headerEnd, bodyLength),
  };
}
