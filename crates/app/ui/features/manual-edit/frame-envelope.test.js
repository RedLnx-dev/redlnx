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

import { describe, expect, test } from 'bun:test';
import { FRAME_ENVELOPE_VERSION, parseFrameEnvelope } from './frame-envelope.js';

function buildEnvelope({
  magic = 'RLXF',
  version = FRAME_ENVELOPE_VERSION,
  header = { photoId: '/photos/DAN26105.RAF', generation: 7, fullRes: false, maxDim: 2048 },
  headerJson = null,
  body = new Uint8Array([0xff, 0xd8, 0xff, 0xd9]),
  headerLengthOverride = null,
} = {}) {
  const headerBytes = new TextEncoder().encode(headerJson ?? JSON.stringify(header));
  const buffer = new ArrayBuffer(16 + headerBytes.length + body.length);
  const view = new DataView(buffer);
  const bytes = new Uint8Array(buffer);
  bytes.set(new TextEncoder().encode(magic), 0);
  view.setUint16(4, version, true);
  view.setUint16(6, 0, true);
  view.setUint32(8, headerLengthOverride ?? headerBytes.length, true);
  view.setUint32(12, body.length, true);
  bytes.set(headerBytes, 16);
  bytes.set(body, 16 + headerBytes.length);
  return buffer;
}

describe('frame envelope', () => {
  test('reads metadata and body out of one message', () => {
    const body = new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]);
    const frame = parseFrameEnvelope(
      buildEnvelope({
        header: {
          photoId: '/photos/a.RAF',
          generation: 42,
          fullRes: true,
          maxDim: 7728,
          routingReason: 'scopes',
        },
        body,
      })
    );

    expect(frame.photoId).toBe('/photos/a.RAF');
    expect(frame.generation).toBe(42);
    expect(frame.fullRes).toBe(true);
    expect(frame.maxDim).toBe(7728);
    expect(frame.routingReason).toBe('scopes');
    expect(Array.from(frame.bytes)).toEqual(Array.from(body));
  });

  test('rejects a bad magic', () => {
    expect(() => parseFrameEnvelope(buildEnvelope({ magic: 'XLXF' }))).toThrow();
  });

  test('rejects an unknown version', () => {
    expect(() => parseFrameEnvelope(buildEnvelope({ version: 99 }))).toThrow();
  });

  test('rejects a truncated header', () => {
    const full = buildEnvelope();
    expect(() => parseFrameEnvelope(full.slice(0, 20))).toThrow();
    expect(() => parseFrameEnvelope(buildEnvelope({ headerLengthOverride: 0xffff }))).toThrow();
  });
});
