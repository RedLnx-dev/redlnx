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

// Compile the Svelte islands to ESM + CSS in ./dist, served from crates/app/ui
// in dev and staged by build.rs for release. `bun run build`; cargo never
// runs Bun.
import { SveltePlugin } from 'bun-plugin-svelte';
import {
  copyFile,
  mkdir,
  readFile,
  readdir,
  rm,
} from 'node:fs/promises';
import { basename, dirname, extname, join, relative, resolve } from 'node:path';
import {
  prepareBuildOutput,
  validateCopiedBuildOutput,
} from './scripts/build-output-contract.js';

const SRC_DIR = resolve(import.meta.dir, 'src');
const OUT_DIR = './dist';
const BUILD_DIR = './.dist-next';

// Empty the dir instead of removing it: on Windows (OneDrive/Defender-synced
// paths) a fresh dir node is briefly handle-locked and `rm` throws EBUSY.
// Bun.build re-creates the dir if absent.
async function cleanOutDir(dir) {
  let entries;
  try {
    entries = await readdir(dir);
  } catch {
    await mkdir(dir, { recursive: true });
    return;
  }
  await Promise.all(
    entries.map((name) => rm(join(dir, name), { recursive: true, force: true })),
  );
}

async function filesEqual(left, right) {
  try {
    const [leftBytes, rightBytes] = await Promise.all([
      readFile(left),
      readFile(right),
    ]);
    return leftBytes.equals(rightBytes);
  } catch {
    return false;
  }
}

async function syncOutDir(sourceDir, targetDir) {
  await mkdir(targetDir, { recursive: true });
  const sourceEntries = await readdir(sourceDir, { withFileTypes: true });
  const targetEntries = await readdir(targetDir, { withFileTypes: true });
  const sourceNames = new Set(sourceEntries.map((entry) => entry.name));
  const stats = { updated: 0, removed: 0, unchanged: 0 };

  for (const entry of sourceEntries) {
    const source = join(sourceDir, entry.name);
    const target = join(targetDir, entry.name);
    if (entry.isDirectory()) {
      const nested = await syncOutDir(source, target);
      stats.updated += nested.updated;
      stats.removed += nested.removed;
      stats.unchanged += nested.unchanged;
      continue;
    }
    if (!entry.isFile()) {
      throw new Error(`unsupported build output: ${source}`);
    }
    if (await filesEqual(source, target)) {
      stats.unchanged += 1;
    } else {
      await copyFile(source, target);
      stats.updated += 1;
    }
  }

  for (const entry of targetEntries) {
    if (sourceNames.has(entry.name)) continue;
    await rm(join(targetDir, entry.name), { recursive: true, force: true });
    stats.removed += 1;
  }
  return stats;
}

// One entry per island. S1+ append their entry here; each island's mount partial
// loads `<entry>.js` (+ `<entry>.css` when the island has a <style> block).
const ENTRYPOINTS = [
  './src/manual-edit-svelte-entry.js',
  './src/app-shell-entry.js',
  './src/console-entry.js',
  './src/train-svelte-entry.js',
  './src/batch-svelte-entry.js',
  './src/packs-svelte-entry.js',
  './src/settings-svelte-entry.js',
  './src/liberation-svelte-entry.js',
  './src/onboarding-svelte-entry.js',
  './src/library-grid-svelte-entry.js',
  './src/launcher-motion-entry.js',
  './src/print-entry.js',
  './src/second-window-entry.js',
];
const ENTRY_NAMES = ENTRYPOINTS.map((entry) => basename(entry, extname(entry)));

// The vanilla UI tree stays external to every island: module identity is the
// resolved URL, and a bundled copy forks shared state (scopes, preview, i18n).
// Vanilla = resolves outside svelte/src; an intra-src `../lib/...` import must
// bundle (externalised, it 404s and drops its CSS). Bun keeps external
// specifiers verbatim and src/ sits at dist/'s depth, so only top-level src/
// files may name `../../features/…`; nested ones go through ./lib/store-bridge.js.
const externalVanillaTree = {
  name: 'redlnx:external-vanilla-tree',
  setup(build) {
    build.onResolve({ filter: /^\.\.[\\/]/ }, (args) => {
      // The bundled Svelte runtime (node_modules) also uses `../` internally —
      // those MUST bundle, so let Bun resolve them normally.
      if (!args.importer || args.importer.includes('node_modules')) return undefined;
      // Data has no module identity to share (the render crate's measured
      // tables, the repository CHANGELOG.md): it is bundled like any value.
      if (args.path.endsWith('.json') || args.path.endsWith('.md')) return undefined;
      const target = resolve(dirname(args.importer), args.path);
      const rel = relative(SRC_DIR, target);
      const escapesSrc = rel === '' || rel.startsWith('..');
      return escapesSrc ? { path: args.path, external: true } : undefined;
    });
  },
};

await cleanOutDir(BUILD_DIR);

const result = await Bun.build({
  entrypoints: ENTRYPOINTS,
  outdir: BUILD_DIR,
  target: 'browser',
  format: 'esm',
  naming: { entry: '[name].[ext]', chunk: '[name]-[hash].[ext]', asset: '[name].[ext]' },
  splitting: true,
  plugins: [externalVanillaTree, SveltePlugin({ development: false })],
});

if (!result.success) {
  console.error('[ui-svelte] build FAILED:');
  for (const log of result.logs) console.error(log);
  process.exit(1);
}

const outputContract = await prepareBuildOutput({
  buildDir: BUILD_DIR,
  outDir: OUT_DIR,
  entryNames: ENTRY_NAMES,
  outputs: result.outputs,
});
// Map resources are served locally and requested only by an opened map.
const MAP_ASSETS = [
  ['dist/maplibre-gl.css', 'maplibre-gl.css'],
  ['dist/maplibre-gl-worker.mjs', 'maplibre-gl-worker.mjs'],
  ['LICENSE.txt', 'maplibre-LICENSE.txt'],
];
for (const [source, name] of MAP_ASSETS) {
  await copyFile(join('node_modules/maplibre-gl', source), join(BUILD_DIR, name));
  outputContract.files.push(name);
}
const syncStats = await syncOutDir(BUILD_DIR, OUT_DIR);
await validateCopiedBuildOutput(outputContract);
await rm(BUILD_DIR, { recursive: true, force: true });

const cwd = process.cwd();
console.log(
  `[ui-svelte] built ${outputContract.files.length} file(s) → ${OUT_DIR} ` +
    `(${syncStats.updated} updated, ${syncStats.removed} removed, ` +
    `${syncStats.unchanged} unchanged)`,
);
for (const out of result.outputs) {
  const stagedPath = out.path.replace(resolve(BUILD_DIR), resolve(OUT_DIR));
  console.log(`  ${stagedPath.replace(cwd, '.')}  (${out.kind})`);
}
