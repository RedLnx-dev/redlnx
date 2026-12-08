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
import { buildBatchExportPayload } from './export-payload.js';

describe('batch export payload', () => {
  test('physical resolution uses the camelCase command wire', () => {
    const payload = buildBatchExportPayload({
      photos: ['photo.raw'],
      outputDirectory: 'out',
      format: 'png16',
      quality: 100,
      denoise: false,
      maxDimension: null,
      resolutionDpi: 600,
      outputProfile: 'display-p3',
      embedMetadata: false,
      lrSeamV1: false,
    });
    expect(payload.resolutionDpi).toBe(600);
    expect(payload).not.toHaveProperty('resolution_dpi');
  });

  test('formats without selectable wide gamut use their truthful profile', () => {
    const base = {
      photos: ['photo.raw'],
      outputDirectory: 'out',
      quality: 90,
      denoise: false,
      maxDimension: null,
      resolutionDpi: 300,
      embedMetadata: true,
      lrSeamV1: false,
    };
    expect(buildBatchExportPayload({ ...base, format: 'avif', outputProfile: 'display-p3' }).outputProfile).toBe('display-p3');
    expect(buildBatchExportPayload({ ...base, format: 'tiff32f', outputProfile: 'adobe-rgb' }).outputProfile).toBe('rec2020');
  });
});
