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

// i18n key inventory: leaf keys of crates/app/ui/i18n/locales/en.js vs every
// t('key') / data-i18n*="key" literal in crates/app/ui/**/*.{js,svelte,html}.
// Reports unreferenced and duplicate keys (found by a brace-tracking scan; an
// import would collapse duplicates). A referenced prefix covers its
// descendants, since dynamic keys (t('nav.' + x)) cannot be resolved.
import { readdir, readFile } from 'node:fs/promises';
import { join, relative, resolve } from 'node:path';

const UI_DIR = resolve(import.meta.dir, '..', '..', '..'); // crates/app/ui
const EN_JS = resolve(UI_DIR, 'i18n', 'locales', 'en.js');

const rel = (p) => relative(UI_DIR, p).replaceAll('\\', '/');

// Tokenise strings / { } / : with a path stack; returns { leaves, dups } as dotted paths.
function scanKeys(src) {
  const stack = [];
  const leaves = [];
  const seen = new Set();
  const dups = [];
  let pendingKey = null; // last string token (a candidate key)
  let i = 0;
  const n = src.length;
  while (i < n) {
    const c = src[i];
    if (c === '"' || c === "'") {
      const quote = c;
      let s = '';
      i++;
      while (i < n && src[i] !== quote) {
        if (src[i] === '\\') {
          s += src[i + 1];
          i += 2;
        } else {
          s += src[i];
          i++;
        }
      }
      i++; // closing quote
      pendingKey = s;
      continue;
    }
    if (c === ':') {
      // pendingKey is a key at the current path; decide object vs leaf by next token.
      let j = i + 1;
      while (j < n && /\s/.test(src[j])) j++;
      if (pendingKey !== null) {
        if (src[j] === '{') {
          stack.push(pendingKey);
          i = j + 1;
          pendingKey = null;
          continue;
        }
        const path = [...stack, pendingKey].join('.');
        if (seen.has(path)) dups.push(path);
        else {
          seen.add(path);
          leaves.push(path);
        }
      }
      pendingKey = null;
      i++;
      continue;
    }
    if (c === '}') {
      stack.pop();
      pendingKey = null;
      i++;
      continue;
    }
    i++;
  }
  return { leaves, dups };
}

// Keys also travel as config props (labelKey: 'jobs.jobImport', titleKey, ...)
// resolved through t() elsewhere, so any quoted literal equal to a key counts
// as a reference. This prefers missing an orphan to flagging a live string.
const STRING_LITERAL_RE = /(['"`])((?:[A-Za-z0-9_]+\.)+[A-Za-z0-9_]+)\1/g;
// Template-literal keys (t(`engine.${engine}Title`)) become a regex of the keys
// they can produce.
const TEMPLATE_RE = /`([A-Za-z0-9_.]*\$\{[^`]*?\}[A-Za-z0-9_.${}]*)`/g;

function templateToRegex(tpl) {
  // A placeholder may span dots and hyphens (status ids such as in-flight),
  // hence [A-Za-z0-9_.-]+: broad on purpose, it prefers missing an orphan to
  // flagging a live key.
  const parts = tpl.split(/\$\{[^}]*\}/);
  const escaped = parts.map((p) => p.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  const body = escaped.join('[A-Za-z0-9_.-]+');
  try {
    return new RegExp('^' + body + '$');
  } catch {
    return null;
  }
}

async function* walk(dir) {
  let entries;
  try {
    entries = await readdir(dir, { withFileTypes: true });
  } catch {
    return;
  }
  for (const e of entries) {
    const p = join(dir, e.name);
    if (e.isDirectory()) {
      if (['node_modules', 'dist', 'vendor', 'scripts'].includes(e.name)) continue;
      yield* walk(p);
    } else if (/\.(js|svelte|html)$/.test(e.name)) {
      yield p;
    }
  }
}

async function referencedKeys() {
  const refs = new Set();
  const patterns = [];
  for await (const f of walk(UI_DIR)) {
    // Skip the locale tables themselves (definitions, not references).
    if (f.replaceAll('\\', '/').includes('/i18n/locales/')) continue;
    const text = await readFile(f, 'utf8');
    STRING_LITERAL_RE.lastIndex = 0;
    let m;
    while ((m = STRING_LITERAL_RE.exec(text)) !== null) refs.add(m[2]);
    // Also capture data-i18n attribute values (single-segment keys are rare but
    // the dotted-literal regex above already covers the common nested case).
    const di = /data-i18n(?:-[a-z]+)?\s*=\s*["']([^"']+)["']/g;
    let d;
    while ((d = di.exec(text)) !== null) refs.add(d[1]);
    // A page that imports a locale table reads it by property path
    // (messages.launcher.ready).
    for (const p of text.matchAll(/\bmessages\.((?:[A-Za-z0-9_]+\.)*[A-Za-z0-9_]+)/g)) refs.add(p[1]);
    // Only templates anchored to a literal dotted namespace count; a bare
    // `${x}` would match every key and hide every orphan.
    TEMPLATE_RE.lastIndex = 0;
    let tm;
    while ((tm = TEMPLATE_RE.exec(text)) !== null) {
      if (!/^[a-z][A-Za-z0-9_]*\./.test(tm[1])) continue;
      const re = templateToRegex(tm[1]);
      if (re) patterns.push(re);
    }
  }
  return { refs, patterns };
}

export async function i18n() {
  const src = await readFile(EN_JS, 'utf8');
  const { leaves, dups } = scanKeys(src);
  const { refs, patterns } = await referencedKeys();

  // Used = referenced exactly, prefix either way, or matched by a template
  // pattern.
  const refList = [...refs];
  const isUsed = (key) =>
    refs.has(key) ||
    refList.some((r) => key.startsWith(r + '.') || r.startsWith(key + '.')) ||
    patterns.some((re) => re.test(key));

  const unreferenced = leaves.filter((k) => !isUsed(k)).sort();
  return {
    definedCount: leaves.length,
    referencedCount: refs.size,
    duplicates: [...new Set(dups)].sort(),
    unreferenced,
  };
}

if (import.meta.main) {
  const r = await i18n();
  console.log(
    `[3] i18n — ${r.definedCount} keys defined (en.js), ${r.referencedCount} referenced; ` +
      `${r.duplicates.length} duplicate, ${r.unreferenced.length} unreferenced`,
  );
  if (r.duplicates.length) {
    console.log('  duplicate keys in en.js (object literal collapses these — last wins):');
    for (const k of r.duplicates) console.log(`    ${k}`);
  }
  if (r.unreferenced.length) {
    console.log('  defined-but-never-referenced (dead strings; dynamic-key prefixes suppressed):');
    for (const k of r.unreferenced) console.log(`    ${k}`);
  } else {
    console.log('  no unreferenced keys');
  }
  process.exit(r.duplicates.length || r.unreferenced.length ? 1 : 0);
}
