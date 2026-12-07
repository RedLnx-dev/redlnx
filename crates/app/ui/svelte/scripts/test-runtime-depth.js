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

// The island build keeps the vanilla UI tree external and preserves the
// specifier verbatim, so a nested bridge (src/lib/i18n.js) writes it at
// the depth of dist/, where it runs. `bun test` resolves from the source file
// instead; this preload resolves the same specifiers from dist/, as the app does.
import { plugin } from 'bun';
import { dirname, relative, resolve } from 'node:path';

const SRC_DIR = resolve(import.meta.dir, '../src');
const DIST_DIR = resolve(import.meta.dir, '../dist');

plugin({
  name: 'redlnx:vanilla-tree-runtime-depth',
  setup(build) {
    build.onResolve({ filter: /^\.\.[\\/]/ }, (args) => {
      if (!args.importer || relative(SRC_DIR, args.importer).startsWith('..')) return undefined;
      const rel = relative(SRC_DIR, resolve(dirname(args.importer), args.path));
      if (rel !== '' && !rel.startsWith('..')) return undefined;
      return { path: resolve(DIST_DIR, args.path) };
    });
  },
});
