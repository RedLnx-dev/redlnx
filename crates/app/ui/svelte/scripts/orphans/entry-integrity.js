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

// Entry / partial integrity: reports build.js ENTRYPOINTS no partial or page
// mounts, and partials/** no data-partial="NAME" in index.shell.html includes.
// Scene/dataset partials are listed apart.
import { readdir, readFile } from 'node:fs/promises';
import { basename, join, relative, resolve } from 'node:path';
import { isEarmarkedPartial } from './allowlist.js';

const UI_DIR = resolve(import.meta.dir, '..', '..', '..'); // crates/app/ui
const BUILD_JS = resolve(import.meta.dir, '..', '..', 'build.js');
const SHELL = resolve(UI_DIR, 'index.shell.html');
const PARTIALS_DIR = resolve(UI_DIR, 'partials');

const rel = (p) => relative(UI_DIR, p).replaceAll('\\', '/');

function entrypointNames(buildSrc) {
  const start = buildSrc.indexOf('ENTRYPOINTS = [');
  if (start < 0) return [];
  const body = buildSrc.slice(start, buildSrc.indexOf(']', start));
  const names = [];
  const re = /['"`]\.\/src\/([^'"`]+)\.js['"`]/g;
  let m;
  while ((m = re.exec(body)) !== null) names.push(m[1]);
  return names;
}

async function* walkHtml(dir) {
  for (const e of await readdir(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) yield* walkHtml(p);
    else if (e.name.endsWith('.html')) yield p;
  }
}

export async function entryIntegrity() {
  const buildSrc = await readFile(BUILD_JS, 'utf8');
  const entries = entrypointNames(buildSrc);

  const distRe = () => /svelte\/dist\/([^'"`./]+)\.js/g;

  // Gather every partial file + the dist/<entry>.js references inside partials.
  const partialFiles = [];
  const distRefs = new Set(); // entry names mounted somewhere (partial or shell head)
  for await (const f of walkHtml(PARTIALS_DIR)) {
    partialFiles.push(f);
    const text = await readFile(f, 'utf8');
    const re = distRe();
    let m;
    while ((m = re.exec(text)) !== null) distRefs.add(m[1]);
  }

  // data-partial NAME = partial basename. The top-level pages also load some
  // entries directly (the shell's app-shell-entry, the launcher's motion); count
  // those too.
  const shell = await readFile(SHELL, 'utf8');
  for (const e of await readdir(UI_DIR, { withFileTypes: true })) {
    if (!e.isFile() || !e.name.endsWith('.html')) continue;
    const page = await readFile(resolve(UI_DIR, e.name), 'utf8');
    const re = distRe();
    let m;
    while ((m = re.exec(page)) !== null) distRefs.add(m[1]);
  }
  const mounted = new Set();
  const dpRe = /data-partial="([^"]+)"/g;
  let mm;
  while ((mm = dpRe.exec(shell)) !== null) mounted.add(mm[1]);

  const entriesWithoutPartial = entries.filter((e) => !distRefs.has(e)).sort();

  const danglingPartials = [];
  const danglingEarmarked = [];
  for (const f of partialFiles) {
    const name = basename(f, '.html');
    if (mounted.has(name)) continue;
    const r = rel(f);
    (isEarmarkedPartial(r) ? danglingEarmarked : danglingPartials).push(r);
  }
  danglingPartials.sort();
  danglingEarmarked.sort();

  return {
    entryCount: entries.length,
    partialCount: partialFiles.length,
    mountedCount: mounted.size,
    entriesWithoutPartial,
    danglingPartials,
    danglingEarmarked,
  };
}

if (import.meta.main) {
  const r = await entryIntegrity();
  console.log(
    `[4] entry/partial integrity — ${r.entryCount} island entries, ${r.partialCount} partials, ` +
      `${r.mountedCount} shell mounts; ${r.entriesWithoutPartial.length} entries w/o partial, ` +
      `${r.danglingPartials.length} dangling partials, ${r.danglingEarmarked.length} earmarked`,
  );
  if (r.entriesWithoutPartial.length) {
    console.log('  island entry with NO mounting partial (built but never loaded):');
    for (const e of r.entriesWithoutPartial) console.log(`    ${e}`);
  }
  if (r.danglingPartials.length) {
    console.log('  partial NOT included by any data-partial mount (dead HTML):');
    for (const p of r.danglingPartials) console.log(`    ${p}`);
  }
  if (r.danglingEarmarked.length) {
    console.log('  EARMARK: scorpora-fork, NON rimuovere (dataset/scene partials):');
    for (const p of r.danglingEarmarked) console.log(`    ${p}`);
  }
  if (!r.entriesWithoutPartial.length && !r.danglingPartials.length) {
    console.log('  entries and partials all wired');
  }
  process.exit(r.entriesWithoutPartial.length || r.danglingPartials.length ? 1 : 0);
}
