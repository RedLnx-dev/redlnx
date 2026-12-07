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

import { access, readFile, writeFile } from 'node:fs/promises';
import { dirname, isAbsolute, join, relative, resolve } from 'node:path';

const MARKERS = [
  'redlnx:library-data-changed',
  'redlnx.library.browser.photoSort',
  'redlnx.library.scope-covers',
];

function pathKey(path) {
  return path.replaceAll('\\', '/');
}

function comparePaths(left, right) {
  const leftKey = pathKey(left);
  const rightKey = pathKey(right);
  return leftKey < rightKey ? -1 : leftKey > rightKey ? 1 : 0;
}

function outputPath(buildDir, path) {
  const resolved = resolve(path);
  const name = relative(buildDir, resolved);
  if (!name || name.startsWith('..') || isAbsolute(name)) {
    throw new Error(`build output escapes build directory: ${path}`);
  }
  return name;
}

function markerCount(source, marker) {
  let count = 0;
  let offset = 0;
  while ((offset = source.indexOf(marker, offset)) !== -1) {
    count += 1;
    offset += marker.length;
  }
  return count;
}

async function writeSharedCss(buildDir, entryNames, outputs) {
  const entryCss = new Set(entryNames.map((name) => `${name}.css`));
  const chunks = outputs
    .filter(({ name }) => name.endsWith('.css') && !entryCss.has(pathKey(name)))
    .sort(({ name: left }, { name: right }) => comparePaths(left, right));
  const sources = await Promise.all(chunks.map(({ path }) => readFile(path, 'utf8')));
  const shared = sources
    .map((source) => (source.endsWith('\n') ? source : `${source}\n`))
    .join('');
  await writeFile(join(buildDir, 'shared.css'), shared);
}

async function ensureEntries(buildDir, entryNames) {
  for (const entryName of [...entryNames].sort(comparePaths)) {
    await access(join(buildDir, `${entryName}.js`));
    const cssPath = join(buildDir, `${entryName}.css`);
    try {
      await access(cssPath);
    } catch {
      await writeFile(cssPath, '');
    }
  }
}

async function validateMarkers(outputs) {
  const sources = await Promise.all(
    outputs.filter(({ name }) => name.endsWith('.js')).map(({ path }) => readFile(path, 'utf8')),
  );
  for (const marker of MARKERS) {
    const count = sources.reduce((total, source) => total + markerCount(source, marker), 0);
    if (count !== 1) {
      throw new Error(`build marker ${marker} must occur exactly once, found ${count}`);
    }
  }
}

function relativeImports(source, extension) {
  const pattern = extension === '.css'
    ? /@import\s+(?:url\(\s*)?["'](\.\.?\/[^"']+)["']/g
    : /\b(?:from\s*|import\s*(?:\(\s*)?)["'](\.\.?\/[^"']+)["']/g;
  return [...source.matchAll(pattern)].map((match) => match[1]);
}

async function validateRelativeImports(files) {
  const missing = [];
  for (const path of files) {
    const extension = path.endsWith('.css') ? '.css' : path.endsWith('.js') ? '.js' : null;
    if (!extension) continue;
    const source = await readFile(path, 'utf8');
    for (const specifier of relativeImports(source, extension)) {
      const target = resolve(dirname(path), specifier.split(/[?#]/, 1)[0]);
      try {
        await access(target);
      } catch {
        missing.push(`${path} -> ${specifier}`);
      }
    }
  }
  if (missing.length > 0) {
    throw new Error(`relative import(s) do not resolve:\n${missing.join('\n')}`);
  }
}

export async function prepareBuildOutput({ buildDir, outDir, entryNames, outputs }) {
  const resolvedBuildDir = resolve(buildDir);
  const declared = outputs.map((output) => ({
    path: resolve(output.path),
    name: outputPath(resolvedBuildDir, output.path),
  }));
  await Promise.all(declared.map(({ path }) => access(path)));
  await writeSharedCss(resolvedBuildDir, entryNames, declared);
  await ensureEntries(resolvedBuildDir, entryNames);
  await validateMarkers(declared);

  const files = [...new Set([
    ...declared.map(({ name }) => name),
    'shared.css',
    ...entryNames.map((name) => `${name}.css`),
  ])].sort(comparePaths);
  await validateRelativeImports(files.map((name) => join(resolvedBuildDir, name)));

  return { buildDir: resolvedBuildDir, outDir: resolve(outDir), files };
}

export async function validateCopiedBuildOutput({ buildDir, outDir, files }) {
  const missing = [];
  for (const name of files) {
    try {
      const [source, copied] = await Promise.all([
        readFile(join(buildDir, name)),
        readFile(join(outDir, name)),
      ]);
      if (!source.equals(copied)) missing.push(name);
    } catch {
      missing.push(name);
    }
  }
  if (missing.length > 0) {
    throw new Error(`build output(s) were not copied:\n${missing.join('\n')}`);
  }
}
