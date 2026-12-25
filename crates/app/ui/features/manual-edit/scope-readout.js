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

export const SCOPE_READOUT_VERSION = 3;

const MAGIC = [0x52, 0x4c, 0x58, 0x53];
const PREFIX_LENGTH = 64;
const HAS_HISTOGRAM = 1;
const HAS_WAVEFORM = 2;
const HAS_VECTORSCOPE = 4;
const TIERS = ['thumbnail', 'progressive', 'full'];
const QUALITIES = ['instant', 'interactive', 'settled'];

function bodyView(body) {
  if (!body) return null;
  if (body instanceof ArrayBuffer) return { buffer: body, byteOffset: 0, byteLength: body.byteLength };
  if (body.buffer instanceof ArrayBuffer) {
    return { buffer: body.buffer, byteOffset: body.byteOffset, byteLength: body.byteLength };
  }
  return null;
}

export function admitsScopeReadout(current, candidate) {
  if (!candidate) return false;
  if (!current) return true;
  if (candidate.generation !== current.generation) return candidate.generation > current.generation;
  if (candidate.coherenceId !== current.coherenceId) return false;
  if (candidate.qualityRank !== current.qualityRank) return candidate.qualityRank > current.qualityRank;
  // The same frame can be requested again after a redraw or panel setting
  // change. Only newly requested instruments need another publication.
  return ['histogram', 'waveform', 'vectorscope'].some((key) => candidate[key] && !current[key]);
}

export function parseScopeReadout(body) {
  const bytes = bodyView(body);
  if (!bytes || bytes.byteLength === 0) return null;
  if (bytes.byteLength < PREFIX_LENGTH) throw new Error('scope readout shorter than its prefix');
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  for (let i = 0; i < MAGIC.length; i += 1) {
    if (view.getUint8(i) !== MAGIC[i]) throw new Error('scope readout magic mismatch');
  }
  const version = view.getUint16(4, true);
  if (version !== SCOPE_READOUT_VERSION) throw new Error(`unsupported scope readout version ${version}`);
  const flags = view.getUint16(6, true);
  const qualityRank = view.getUint8(41);
  const histogramBins = view.getUint16(48, true);
  const waveformColumns = view.getUint16(50, true);
  const waveformBins = view.getUint16(52, true);
  const vectorscopeSize = view.getUint16(54, true);
  const readout = {
    generation: Number(view.getBigUint64(16, true)),
    coherenceId: Number(view.getBigUint64(24, true)),
    width: view.getUint32(8, true),
    height: view.getUint32(12, true),
    pixelsCovered: Number(view.getBigUint64(32, true)),
    sourceTier: TIERS[view.getUint8(40)] ?? 'unknown',
    quality: QUALITIES[qualityRank] ?? 'unknown',
    qualityRank,
    hasBlack: view.getUint8(46) !== 0,
    domain: {
      primaries: view.getUint8(42) === 1 ? 'srgb' : 'unknown',
      transfer: view.getUint8(43) === 1 ? 'srgb' : 'unknown',
      whitePoint: view.getUint8(44) === 1 ? 'd65' : 'unknown',
      range: view.getUint8(45) === 1 ? 'full' : 'unknown',
      histogramBins,
      waveformColumns,
      waveformBins,
      vectorscopeSize,
    },
    histogram: null,
    waveform: null,
    vectorscope: null,
  };

  let at = PREFIX_LENGTH;
  const words = (count) => {
    const end = at + count * 4;
    if (bytes.byteLength < end) throw new Error('scope readout truncated');
    const absolute = bytes.byteOffset + at;
    if (absolute % 4 !== 0) throw new Error('scope readout bucket alignment mismatch');
    const out = new Uint32Array(bytes.buffer, absolute, count);
    at = end;
    return out;
  };
  const channels = (length) => ({
    r: words(length),
    g: words(length),
    b: words(length),
    luma: words(length),
  });

  if (flags & HAS_HISTOGRAM) readout.histogram = channels(histogramBins);
  if (flags & HAS_WAVEFORM) {
    if (!waveformColumns || !waveformBins) throw new Error('scope readout waveform has no buckets');
    readout.waveform = {
      columns: waveformColumns,
      bins: waveformBins,
      ...channels(waveformColumns * waveformBins),
    };
  }
  if (flags & HAS_VECTORSCOPE) {
    if (!vectorscopeSize) throw new Error('scope readout vectorscope has no grid');
    readout.vectorscope = { size: vectorscopeSize, counts: words(vectorscopeSize ** 2) };
  }
  return readout;
}
