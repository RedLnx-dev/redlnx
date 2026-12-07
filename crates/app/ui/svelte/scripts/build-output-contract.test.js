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
import { copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import {
  prepareBuildOutput,
  validateCopiedBuildOutput,
} from './build-output-contract.js';

const MARKERS = [
  'redlnx:library-data-changed',
  'redlnx.library.browser.photoSort',
  'redlnx.library.scope-covers',
];
const MARKER_SOURCE = MARKERS.map((marker, index) => `const marker${index} = '${marker}';`).join('\n');

async function withFixture(files, run) {
  const root = await mkdtemp(join(tmpdir(), 'redlnx-build-contract-'));
  const buildDir = join(root, 'build');
  const outDir = join(root, 'out');
  await mkdir(buildDir, { recursive: true });
  const outputs = [];
  for (const [name, source] of Object.entries(files)) {
    const path = join(buildDir, name);
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, source);
    outputs.push({ path });
  }
  try {
    return await run({ buildDir, outDir, outputs });
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}

async function copyContract({ buildDir, outDir, files }) {
  for (const name of files) {
    const target = join(outDir, name);
    await mkdir(dirname(target), { recursive: true });
    await copyFile(join(buildDir, name), target);
  }
}

test('accepts one occurrence of every state marker', async () => {
  await withFixture({
    'alpha-entry.js': MARKER_SOURCE,
    'alpha-entry.css': '.alpha {}\n',
  }, async ({ buildDir, outDir, outputs }) => {
    const contract = await prepareBuildOutput({
      buildDir,
      outDir,
      entryNames: ['alpha-entry'],
      outputs,
    });
    await copyContract(contract);
    await expect(validateCopiedBuildOutput(contract)).resolves.toBeUndefined();
  });
});

test('rejects a duplicated state marker', async () => {
  await withFixture({
    'alpha-entry.js': `${MARKER_SOURCE}\nconst duplicate = 'redlnx:library-data-changed';`,
    'alpha-entry.css': '',
  }, async ({ buildDir, outDir, outputs }) => {
    await expect(prepareBuildOutput({
      buildDir,
      outDir,
      entryNames: ['alpha-entry'],
      outputs,
    })).rejects.toThrow('redlnx:library-data-changed must occur exactly once, found 2');
  });
});

test('creates a stable empty stylesheet for an entry without CSS output', async () => {
  await withFixture({
    'alpha-entry.js': MARKER_SOURCE,
  }, async ({ buildDir, outDir, outputs }) => {
    await prepareBuildOutput({
      buildDir,
      outDir,
      entryNames: ['alpha-entry'],
      outputs,
    });
    expect(await readFile(join(buildDir, 'alpha-entry.css'), 'utf8')).toBe('');
  });
});

test('combines shared CSS in deterministic path order without deleting chunks', async () => {
  await withFixture({
    'alpha-entry.js': MARKER_SOURCE,
    'alpha-entry.css': '',
    'z-shared.css': '.z {}',
    'a-shared.css': '.a {}\n',
  }, async ({ buildDir, outDir, outputs }) => {
    await prepareBuildOutput({
      buildDir,
      outDir,
      entryNames: ['alpha-entry'],
      outputs,
    });
    expect(await readFile(join(buildDir, 'shared.css'), 'utf8')).toBe('.a {}\n.z {}\n');
    expect(await readFile(join(buildDir, 'a-shared.css'), 'utf8')).toBe('.a {}\n');
    expect(await readFile(join(buildDir, 'z-shared.css'), 'utf8')).toBe('.z {}');
  });
});

test('rejects a missing relative import', async () => {
  await withFixture({
    'alpha-entry.js': `${MARKER_SOURCE}\nimport './missing-chunk.js';`,
    'alpha-entry.css': '',
  }, async ({ buildDir, outDir, outputs }) => {
    await expect(prepareBuildOutput({
      buildDir,
      outDir,
      entryNames: ['alpha-entry'],
      outputs,
    })).rejects.toThrow('relative import(s) do not resolve');
  });
});
