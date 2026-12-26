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

import { expect, test } from 'bun:test';
import { tauriDouble } from '../../features/manual-edit/tauri-double.js';
import { adoptPhoto, setAdjustmentField } from '../../features/manual-edit/state.js';
import { setupDevelopAutosave } from '../../features/manual-edit/autosave.js';

const { exportMultiTarget } = await import('./export-bridge.js');

test('an export writes the last edit of the open photo first', async () => {
  setupDevelopAutosave();
  adoptPhoto({ photo_path: 'open.raf', adjustments: { exposure: 0 } });
  setAdjustmentField('exposure', 1.5);
  tauriDouble.invokeArgs.length = 0;

  await exportMultiTarget({ photos: ['open.raf'], outputDirectory: 'out', targets: [] });

  const written = tauriDouble.invokeArgs.filter(({ command }) => command !== 'list_photo_variants');
  expect(written.map(({ command }) => command)).toEqual(['save_xmp_sidecar', 'export_multi_target']);
  expect(written[0].args.adjustments.exposure).toBe(1.5);
});
