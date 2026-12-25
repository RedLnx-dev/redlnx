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

// The repository CHANGELOG.md, bundled into the UI at build time so the
// changelog dialog works offline and always matches the shipped build.
import source from '../../../../../../CHANGELOG.md' with { type: 'text' };

// Inline markup the changelog uses: **bold**, `code`, [text](url) (shown as text).
const INLINE = /(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\([^)]+\))/g;

function inline(text) {
  return text
    .split(INLINE)
    .filter(Boolean)
    .map((part) => {
      if (part.startsWith('**')) return { text: part.slice(2, -2), strong: true };
      if (part.startsWith('`')) return { text: part.slice(1, -1), code: true };
      const link = part.match(/^\[([^\]]+)\]\([^)]+\)$/);
      return { text: link ? link[1] : part };
    });
}

// Minimal Keep a Changelog reader: releases (##), sections (###), list items
// (- or *) and paragraphs become plain blocks the dialog renders as Svelte
// markup, so no HTML is ever injected. The preamble before the first release,
// link reference definitions and table rows (commit lists) are dropped.
export function parseChangelog(text) {
  const blocks = [];
  let open = null;
  let pre = null;
  for (const raw of text.split(/\r?\n/)) {
    if (raw.trimStart().startsWith('```')) {
      open = null;
      if (pre) {
        if (pre.lines.length) blocks.push({ kind: 'pre', text: pre.lines.join('\n') });
        pre = null;
      } else if (blocks.length) {
        pre = { lines: [] };
      }
      continue;
    }
    if (pre) {
      pre.lines.push(raw.replace(/\s+$/, ''));
      continue;
    }
    // Release art is an indented block and not a fenced one, its rows held
    // together by no-break spaces between word joiners: version 0.42 shows the
    // notes of a newer release and knows no code block, but still draws those.
    if (raw.startsWith('    ') && blocks.length && (!open || open.kind === 'pre')) {
      if (open) open.text += `\n${raw.slice(4)}`;
      else blocks.push((open = { kind: 'pre', text: raw.slice(4) }));
      continue;
    }
    if (open?.kind === 'pre') open = null;
    const line = raw.trim();
    if (!line || /^\[[^\]]+\]:\s/.test(line) || line.startsWith('|')) {
      open = null;
      continue;
    }
    const heading = line.match(/^(#{2,3})\s+(.+)$/);
    if (heading) {
      open = null;
      const kind = heading[1].length === 2 ? 'release' : 'section';
      blocks.push({ kind, text: heading[2].replace(/\[([^\]]+)\]/, '$1') });
      continue;
    }
    if (!blocks.length) continue;
    if (/^[-*]\s/.test(line)) {
      open = { kind: 'item', text: line.slice(2) };
      blocks.push(open);
    } else if (open) {
      open.text += ` ${line}`;
    } else {
      open = { kind: 'para', text: line };
      blocks.push(open);
    }
  }
  return blocks.map((block) => (block.kind === 'item' || block.kind === 'para' ? { ...block, parts: inline(block.text) } : block));
}

export const CHANGELOG = parseChangelog(source);

// The top-level items of the latest release: improvements under its Added
// and Changed sections, fixes under Fixed and Security; notes in other
// sections count as neither.
export function countLatestRelease(text) {
  const counts = { improvements: 0, fixes: 0 };
  let releases = 0;
  let kind = null;
  let inFence = false;
  for (const line of text.split(/\r?\n/)) {
    if (line.trimStart().startsWith('```')) {
      inFence = !inFence;
      continue;
    }
    if (inFence) continue;
    if (/^##\s/.test(line) && (releases += 1) > 1) break;
    const section = line.match(/^###\s+(.+)$/);
    if (section) {
      kind = /^(added|changed)\b/i.test(section[1]) ? 'improvements' : /^(fixed|security)\b/i.test(section[1]) ? 'fixes' : null;
    } else if (kind && /^[-*] /.test(line)) {
      counts[kind] += 1;
    }
  }
  return counts;
}

export const LATEST_RELEASE_COUNTS = countLatestRelease(source);
