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

import { invoke } from '../../core/tauri.js';

export const watermarkDefinitionsList = () => invoke('watermark_definitions_list');
export const watermarkDefinitionSave = (definition, previousName = null) =>
  invoke('watermark_definition_save', { definition, previousName });
export const watermarkDefinitionDelete = (name) => invoke('watermark_definition_delete', { name });
export const watermarkDefinitionDuplicate = (name) =>
  invoke('watermark_definition_duplicate', { name });
export const watermarkCheck = (name) => invoke('watermark_check', { name });
export const watermarkFontsList = () => invoke('watermark_fonts_list');
export const watermarkAssetsList = () => invoke('watermark_library_list');
export const watermarkAssetImport = (sourcePath) =>
  invoke('watermark_library_import', { sourcePath });
export const watermarkPackageExport = (name, destination) =>
  invoke('watermark_package_export', { name, destination });
export const watermarkPackageImport = (archive) => invoke('watermark_package_import', { archive });
export const watermarkPreview = (definition, ground, aspect, longEdge = null) =>
  invoke('watermark_preview', { definition, ground, aspect, longEdge });

export function pickImageFile(filters) {
  const dialog = window.__TAURI__?.dialog;
  if (!dialog?.open) return Promise.resolve(null);
  return dialog
    .open({ multiple: false, filters })
    .then((picked) => (typeof picked === 'string' ? picked : picked?.path || null));
}
