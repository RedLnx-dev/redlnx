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

// Fail if emoji / dingbat glyphs are used as literal characters in the UI source.
// Icons must be SVG (see icons.js), never pastel-font emoji. Ranges flagged:
//   U+1F000-1FAFF  pictographs, emoji, symbols & extended
//   U+2600-27BF    misc symbols + dingbats
//   U+2190-21FF    arrows
//   U+2300-23FF    misc technical (gear, media glyphs, ...)
// Scanned trees: svelte/src, styles, and the vanilla ui/*.js entry files.
import { readdir, readFile } from 'node:fs/promises';
import { join, relative, resolve } from 'node:path';

const UI_DIR = resolve(import.meta.dir, '..', '..'); // crates/app/ui
const ROOTS = [
  { dir: resolve(import.meta.dir, '..', 'src'), recurse: true },
  { dir: resolve(UI_DIR, 'styles'), recurse: true },
  { dir: UI_DIR, recurse: false }, // top-level *.js only (app.js, icons*.js)
];
const EXT = new Set(['.js', '.css', '.svelte']);

function isEmoji(cp) {
  return (
    (cp >= 0x1f000 && cp <= 0x1faff) ||
    (cp >= 0x2600 && cp <= 0x27bf) ||
    (cp >= 0x2190 && cp <= 0x21ff) ||
    (cp >= 0x2300 && cp <= 0x23ff)
  );
}

async function* walk(dir, recurse) {
  let entries;
  try {
    entries = await readdir(dir, { withFileTypes: true });
  } catch {
    return;
  }
  for (const e of entries) {
    const p = join(dir, e.name);
    if (e.isDirectory()) {
      if (recurse && e.name !== 'node_modules' && e.name !== 'dist') yield* walk(p, recurse);
    } else if (EXT.has(p.slice(p.lastIndexOf('.')))) {
      yield p;
    }
  }
}

const hits = [];
for (const { dir, recurse } of ROOTS) {
  for await (const file of walk(dir, recurse)) {
    const text = await readFile(file, 'utf8');
    const lines = text.split('\n');
    for (let i = 0; i < lines.length; i++) {
      for (const ch of lines[i]) {
        const cp = ch.codePointAt(0);
        if (isEmoji(cp)) {
          hits.push({
            file: relative(UI_DIR, file).replaceAll('\\', '/'),
            line: i + 1,
            cp: 'U+' + cp.toString(16).toUpperCase().padStart(4, '0'),
            ch,
          });
        }
      }
    }
  }
}

if (hits.length) {
  const byFile = new Map();
  for (const h of hits) byFile.set(h.file, (byFile.get(h.file) ?? 0) + 1);
  console.error(`no-emoji: ${hits.length} glyph(s) in ${byFile.size} file(s) — icons must be SVG:`);
  for (const [file, n] of [...byFile].sort((a, b) => b[1] - a[1])) {
    console.error(`  ${file}: ${n}`);
  }
  for (const h of hits.slice(0, 40)) {
    console.error(`    ${h.file}:${h.line}  ${h.cp} '${h.ch}'`);
  }
  process.exit(1);
}
console.log('no-emoji: clean');
