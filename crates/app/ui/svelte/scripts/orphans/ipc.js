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

// IPC reachability: commands registered by the app's invoke_handler (and the
// handler factories it calls, routed by `owns_command` as `"cmd" => true` arms
// or a `matches!` pattern list) vs invoke('cmd') literals in
// crates/app/ui/**/*.{js,svelte}. Reports never-invoked commands and invokes
// of unregistered ones (they throw). Scene/dataset commands are listed apart.
import { readdir, readFile } from 'node:fs/promises';
import { join, relative, resolve } from 'node:path';
import { isEarmarkedCmd } from './allowlist.js';

const UI_DIR = resolve(import.meta.dir, '..', '..', '..'); // crates/app/ui
const MAIN_RS = resolve(UI_DIR, '..', 'src', 'main.rs');
const APP_DIR = resolve(UI_DIR, '..');

const rel = (p) => relative(UI_DIR, p).replaceAll('\\', '/');

// Mask comments and string literals before balancing Rust delimiters. Preserve
// offsets so a matched function or invocation can be sliced from the source.
function rustCode(src) {
  return src.replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\/|"(?:\\.|[^"\\])*"/g, (s) =>
    s.replace(/[^\n]/g, ' '),
  );
}

function delimitedBody(src, start, open, close) {
  let depth = 0;
  for (let i = start; i < src.length; i++) {
    if (src[i] === open) depth++;
    else if (src[i] === close) {
      depth--;
      if (depth === 0) return src.slice(start + 1, i);
    }
  }
  throw new Error(`Unclosed Rust ${open}${close} block in IPC wiring`);
}

function macroCommands(src) {
  const names = new Set();
  for (const match of src.matchAll(/\bgenerate_handler!\s*\[/g)) {
    const body = delimitedBody(src, match.index + match[0].length - 1, '[', ']');
    // Remove cfg attributes before splitting comma-separated command paths.
    const entries = body.replace(/#\s*\[[^\]]*\]/g, '').split(',');
    for (const entry of entries) {
      const m = entry.trim().match(/^(?:[A-Za-z_][A-Za-z0-9_]*\s*::\s*)*([A-Za-z_][A-Za-z0-9_]*)$/);
      if (m) names.add(m[1]);
    }
  }
  return [...names];
}

async function handlerSource(crateName) {
  const manifest = await readFile(join(APP_DIR, 'Cargo.toml'), 'utf8');
  const dependency = manifest.split('\n').find((line) =>
    line.match(/^\s*([\w-]+)\s*=/)?.[1].replaceAll('-', '_') === crateName,
  );
  const path = dependency?.match(/\bpath\s*=\s*"([^"]+)"/)?.[1];
  if (!path) throw new Error(`No local path dependency for wired IPC handler ${crateName}`);
  return readFile(resolve(APP_DIR, path, 'src', 'lib.rs'), 'utf8');
}

export async function registeredCommands(source, loadHandler = handlerSource) {
  const src = rustCode(source);
  const wired = [...src.matchAll(/\.invoke_handler\s*\(/g)].map((match) =>
    delimitedBody(src, match.index + match[0].length - 1, '(', ')'),
  );
  if (!wired.length) throw new Error('No app invoke_handler wiring found');
  const names = new Set(wired.flatMap(macroCommands));
  const factories = new Set();
  for (const body of wired) {
    for (const match of body.matchAll(/\b([A-Za-z_][A-Za-z0-9_]*)::handler\s*\(/g)) {
      factories.add(match[1]);
    }
    // A factory may be constructed before the closure, but its result must be
    // called inside invoke_handler to count as registered.
    for (const match of src.matchAll(/\blet\s+([A-Za-z_][A-Za-z0-9_]*)\s*=\s*([A-Za-z_][A-Za-z0-9_]*)::handler\s*\(\s*\)/g)) {
      if (new RegExp(`\\b${match[1]}\\s*\\(`).test(body)) factories.add(match[2]);
    }
    for (const match of src.matchAll(/\blet\s+([A-Za-z_][A-Za-z0-9_]*)(?:\s*:\s*[^=;]+)?\s*=\s*(?:tauri::)?generate_handler!\s*\[/g)) {
      if (!new RegExp(`\\b${match[1]}\\s*\\(`).test(body)) continue;
      const commands = delimitedBody(src, match.index + match[0].length - 1, '[', ']');
      for (const command of macroCommands(`generate_handler![${commands}]`)) names.add(command);
    }
  }
  for (const crateName of factories) {
    const source = await loadHandler(crateName);
    const library = rustCode(source);
    const factory = /\bfn\s+handler\s*\(/.exec(library);
    if (!factory) throw new Error(`No handler factory found in ${crateName}`);
    const start = library.indexOf('{', factory.index);
    if (start < 0) throw new Error(`No handler factory body found in ${crateName}`);
    const commands = macroCommands(delimitedBody(library, start, '{', '}'));
    if (!commands.length) throw new Error(`No generate_handler! commands in wired ${crateName}::handler`);
    const routing = /\bfn\s+owns_command\s*\(/.exec(library);
    if (!routing) throw new Error(`No owns_command routing found in wired ${crateName}`);
    const routingStart = library.indexOf('{', routing.index);
    if (routingStart < 0) throw new Error(`No owns_command body found in ${crateName}`);
    const routingBody = delimitedBody(library, routingStart, '{', '}');
    const rawBody = source.slice(routingStart + 1, routingStart + 1 + routingBody.length);
    const stripComments = (text) => text.replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, '');
    const routed = new Set([...stripComments(rawBody).matchAll(/"([A-Za-z_][A-Za-z0-9_]*)"\s*=>\s*true\b/g)].map((match) => match[1]));
    // `matches!(command, "a" | "b")`: every literal after the scrutinee.
    for (const match of routingBody.matchAll(/\bmatches!\s*\(/g)) {
      const open = match.index + match[0].length - 1;
      const args = delimitedBody(routingBody, open, '(', ')');
      const patterns = stripComments(rawBody.slice(open + 1 + args.indexOf(',') + 1, open + 1 + args.length));
      for (const literal of patterns.matchAll(/"([A-Za-z_][A-Za-z0-9_]*)"/g)) routed.add(literal[1]);
    }
    const missing = commands.filter((command) => !routed.has(command));
    const extra = [...routed].filter((command) => !commands.includes(command));
    if (missing.length || extra.length) {
      throw new Error(`IPC routing mismatch in ${crateName}: unrouted [${missing}], unregistered [${extra}]`);
    }
    for (const command of commands) names.add(command);
  }
  return [...names];
}

// `invoke('cmd')`, `invoke?.('cmd')` and `requireInvoke()('cmd')`: any callee
// ending in "invoke", command = first string literal.
const INVOKE_RE =
  /[A-Za-z]*[Ii]nvoke\s*(?:\(\s*\)\s*)?(?:\?\.)?\(\s*['"`]([A-Za-z_][A-Za-z0-9_]*)['"`]/g;
// A command name also travels as data (an engine -> command map, a helper's
// argument) before it reaches invoke(); a quoted literal equal to a registered
// name counts as a call. This prefers missing an orphan to flagging a live one.
const NAME_LITERAL_RE = /['"`]([a-z][a-z0-9_]*)['"`]/g;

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
    } else if (/\.(js|svelte)$/.test(e.name)) {
      yield p;
    }
  }
}

async function invokedCommands() {
  const byCmd = new Map(); // cmd -> Set<file>
  const mentioned = new Set();
  for await (const f of walk(UI_DIR)) {
    const text = await readFile(f, 'utf8');
    for (const literal of text.matchAll(NAME_LITERAL_RE)) mentioned.add(literal[1]);
    let m;
    INVOKE_RE.lastIndex = 0;
    while ((m = INVOKE_RE.exec(text)) !== null) {
      const cmd = m[1];
      if (!byCmd.has(cmd)) byCmd.set(cmd, new Set());
      byCmd.get(cmd).add(rel(f));
    }
  }
  return { byCmd, mentioned };
}

export async function ipc() {
  const src = await readFile(MAIN_RS, 'utf8');
  const registered = new Set(await registeredCommands(src));
  const { byCmd: invoked, mentioned } = await invokedCommands();
  const invokedNames = new Set(invoked.keys());

  const deadActive = [];
  const deadEarmarked = [];
  for (const cmd of [...registered].sort()) {
    if (invokedNames.has(cmd) || mentioned.has(cmd)) continue;
    (isEarmarkedCmd(cmd) ? deadEarmarked : deadActive).push(cmd);
  }

  const unregistered = [];
  for (const cmd of [...invokedNames].sort()) {
    if (!registered.has(cmd)) unregistered.push({ cmd, files: [...invoked.get(cmd)].sort() });
  }

  return {
    registeredCount: registered.size,
    invokedCount: invokedNames.size,
    deadActive,
    deadEarmarked,
    unregistered,
  };
}

if (import.meta.main) {
  const r = await ipc();
  console.log(
    `[2] ipc — ${r.registeredCount} registered, ${r.invokedCount} invoked; ` +
      `${r.deadActive.length} dead (active), ${r.deadEarmarked.length} dead (earmarked), ` +
      `${r.unregistered.length} invoked-but-unregistered`,
  );
  if (r.deadActive.length) {
    console.log('  registered-but-never-invoked (dead Rust commands):');
    for (const c of r.deadActive) console.log(`    ${c}`);
  } else {
    console.log('  no active dead commands');
  }
  if (r.deadEarmarked.length) {
    console.log('  EARMARK: scorpora-fork, NON rimuovere (dataset/scene commands):');
    for (const c of r.deadEarmarked) console.log(`    ${c}`);
  }
  if (r.unregistered.length) {
    console.log('  invoked-but-NOT-registered (BUG — call throws at runtime):');
    for (const u of r.unregistered) console.log(`    ${u.cmd}  <- ${u.files.join(', ')}`);
  }
  // Unregistered invokes are real bugs; dead-active are inventory. Both warrant a
  // non-zero signal for the orchestrator (warn-only unless ORPHANS_STRICT).
  process.exit(r.deadActive.length || r.unregistered.length ? 1 : 0);
}
