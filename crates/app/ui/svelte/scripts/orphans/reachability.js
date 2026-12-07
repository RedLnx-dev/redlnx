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

// JS/Svelte reachability: BFS over the import graph from the entrypoints,
// reporting every *.js / *.svelte nothing reachable imports. (The vanilla
// tree has no package.json, so knip cannot see it.)
//
// Roots (mirror build.js + app.js + convention-registered files):
//   - crates/app/ui/app.js                    (vanilla SPA entry)
//   - crates/app/ui/*.html <script src>       (page scripts: a11y-boot.js, launcher.js)
//   - crates/app/ui/svelte/src/*-entry.js     (every island entry in build.js)
//   - crates/app/ui/svelte/src/stories/*.story.js  (when the folder exists)
//
// Follows static and literal dynamic imports; bare specifiers are ignored.
// An inventory, not a gate.
import { readdir, readFile, stat } from 'node:fs/promises';
import { dirname, join, relative, resolve } from 'node:path';
import { isEarmarkedUiPath } from './allowlist.js';

const UI_DIR = resolve(import.meta.dir, '..', '..', '..'); // crates/app/ui
const SVELTE_SRC = resolve(UI_DIR, 'svelte', 'src');
const SVELTE_DIST = resolve(UI_DIR, 'svelte', 'dist');

const rel = (p) => relative(UI_DIR, p).replaceAll('\\', '/');

async function exists(p) {
  try {
    await stat(p);
    return true;
  } catch {
    return false;
  }
}

// Collect every candidate UI source file (the "universe" reachability is judged
// against). Two buckets: the vanilla tree and the svelte/src component tree.
async function* walkFiles(dir) {
  let entries;
  try {
    entries = await readdir(dir, { withFileTypes: true });
  } catch {
    return;
  }
  for (const e of entries) {
    const p = join(dir, e.name);
    if (e.isDirectory()) {
      if (e.name === 'node_modules' || e.name === 'dist' || e.name === 'vendor') continue;
      yield* walkFiles(p);
    } else if (/\.(js|svelte)$/.test(e.name)) {
      yield p;
    }
  }
}

const VANILLA_ROOT_DIRS = ['core', 'features', 'shared', 'i18n'];

async function collectUniverse() {
  const files = new Set();
  // Vanilla top-level *.js (app.js, icons*.js, styles.css excluded by ext).
  for (const e of await readdir(UI_DIR, { withFileTypes: true })) {
    if (e.isFile() && e.name.endsWith('.js')) files.add(resolve(UI_DIR, e.name));
  }
  for (const d of VANILLA_ROOT_DIRS) {
    for await (const f of walkFiles(resolve(UI_DIR, d))) files.add(f);
  }
  // Svelte component tree (skip generated index + the build/probe scripts).
  for await (const f of walkFiles(SVELTE_SRC)) {
    if (f.endsWith('_index.generated.js')) continue;
    files.add(f);
  }
  return files;
}

// Import specifiers of a file; scanning a whole .svelte is harmless (markup
// has no `import ... from`).
const IMPORT_RE =
  /(?:import|export)\s[^'"`]*?from\s*['"`]([^'"`]+)['"`]|import\s*['"`]([^'"`]+)['"`]|import\s*\(\s*['"`]([^'"`]+)['"`]\s*\)/g;

function specifiers(text) {
  const out = [];
  let m;
  while ((m = IMPORT_RE.exec(text)) !== null) {
    out.push(m[1] ?? m[2] ?? m[3]);
  }
  return out;
}

async function resolveSpecifier(importer, spec) {
  if (!spec.startsWith('.')) return null; // bare → node_modules / svelte runtime
  // Mirror build.js externalVanillaTree: a `..` import from svelte/src that escapes
  // src/ is preserved verbatim and runs from svelte/dist, so resolve it dist-relative
  // (→ crates/app/ui/<rest>). Intra-src and pure-vanilla imports stay importer-relative.
  const naive = resolve(dirname(importer), spec);
  const importerInSrc = !relative(SVELTE_SRC, importer).startsWith('..');
  const escapesSrc = relative(SVELTE_SRC, naive).startsWith('..');
  const base = importerInSrc && escapesSrc ? resolve(SVELTE_DIST, spec) : naive;
  const candidates = [
    base,
    base + '.js',
    base + '.svelte',
    join(base, 'index.js'),
  ];
  for (const c of candidates) {
    if (/\.(js|svelte)$/.test(c) && (await exists(c))) return c;
  }
  return null;
}

// Scripts a top-level page loads itself; the island bundles under svelte/dist
// are already rooted at their src entries.
async function pageScripts() {
  const scripts = [];
  for (const e of await readdir(UI_DIR, { withFileTypes: true })) {
    if (!e.isFile() || !e.name.endsWith('.html')) continue;
    const text = await readFile(resolve(UI_DIR, e.name), 'utf8');
    for (const m of text.matchAll(/<script\b[^>]*\bsrc="([^"]+)"/g)) {
      if (!m[1].includes('svelte/dist/')) scripts.push(resolve(UI_DIR, m[1]));
    }
  }
  return scripts;
}

async function bfs(roots) {
  const reached = new Set();
  const queue = [];
  for (const r of roots) {
    if (await exists(r)) {
      reached.add(r);
      queue.push(r);
    }
  }
  while (queue.length) {
    const cur = queue.shift();
    let text;
    try {
      text = await readFile(cur, 'utf8');
    } catch {
      continue;
    }
    for (const spec of specifiers(text)) {
      const target = await resolveSpecifier(cur, spec);
      if (target && !reached.has(target)) {
        reached.add(target);
        queue.push(target);
      }
    }
  }
  return reached;
}

export async function reachability() {
  // app.js = vanilla SPA entry; build.js = the svelte build orchestrator (so its
  // build-time helpers read as reached, not orphaned).
  const roots = [resolve(UI_DIR, 'app.js'), resolve(SVELTE_SRC, '..', 'build.js')];
  for (const script of await pageScripts()) if (!roots.includes(script)) roots.push(script);
  for (const e of await readdir(SVELTE_SRC, { withFileTypes: true })) {
    if (e.isFile() && e.name.endsWith('-entry.js')) roots.push(resolve(SVELTE_SRC, e.name));
  }
  const storiesDir = resolve(SVELTE_SRC, 'stories');
  for (const e of await readdir(storiesDir).catch(() => [])) {
    if (e.endsWith('.story.js') && !e.startsWith('_')) roots.push(resolve(storiesDir, e));
  }

  const universe = await collectUniverse();
  const reached = await bfs(roots);

  const active = [];
  const earmarked = [];
  for (const f of universe) {
    if (reached.has(f)) continue;
    const r = rel(f);
    (isEarmarkedUiPath(r) ? earmarked : active).push(r);
  }
  active.sort();
  earmarked.sort();
  return {
    rootCount: roots.length,
    universeCount: universe.size,
    reachedInUniverse: reached.size,
    active,
    earmarked,
  };
}

if (import.meta.main) {
  const r = await reachability();
  console.log(
    `[1] reachability — ${r.rootCount} roots, ${r.universeCount} UI source files; ` +
      `${r.active.length} unreachable (active), ${r.earmarked.length} earmarked`,
  );
  if (r.active.length) {
    console.log('  unreachable (candidate orphans to remove):');
    for (const f of r.active) console.log(`    ${f}`);
  } else {
    console.log('  no active unreachable files');
  }
  if (r.earmarked.length) {
    console.log('  EARMARK: scorpora-fork, NON rimuovere (reached via DATASET/SCENE chips):');
    for (const f of r.earmarked) console.log(`    ${f}`);
  }
  process.exit(r.active.length ? 1 : 0);
}
