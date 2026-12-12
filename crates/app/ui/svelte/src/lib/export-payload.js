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

import {
  DEFAULT_EXPORT_RESOLUTION_DPI,
  effectiveMaxFileSizeKb,
  outputProfileForFormat,
} from './export-options.js';

export function buildBatchExportPayload({
  photos,
  outputDirectory,
  format,
  quality,
  maxFileSizeKb,
  denoise,
  maxDimension,
  resolutionDpi,
  outputProfile,
  embedMetadata,
  lrSeamV1,
  outputNames,
  watermarkName,
  plugins,
  existingFiles,
  collisionSuffix,
}) {
  return {
    photos,
    outputDirectory,
    format,
    quality,
    maxFileSizeKb: effectiveMaxFileSizeKb(format, maxFileSizeKb),
    denoise,
    maxDimension: maxDimension || null,
    resolutionDpi: resolutionDpi ?? DEFAULT_EXPORT_RESOLUTION_DPI,
    outputProfile: outputProfileForFormat(format, outputProfile),
    embedMetadata: embedMetadata !== false,
    lrSeamV1: Boolean(lrSeamV1),
    // One name per photo, positional. Absent (or the wrong length) means the
    // backend keeps the source stem — the pre-template behaviour.
    outputNames:
      Array.isArray(outputNames) && outputNames.length === photos.length ? outputNames : null,
    // Empty selection = no mark; the backend refuses a name it cannot find.
    watermarkName: watermarkName || null,
    plugins: plugins || [],
    existingFiles: existingFiles || 'unique',
    collisionSuffix: existingFiles === 'suffix' && collisionSuffix ? collisionSuffix : null,
  };
}
