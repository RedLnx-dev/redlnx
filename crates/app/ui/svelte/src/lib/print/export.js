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

// Serializes the live Print Workspace pages into the exact PrintWriteRequest
// consumed by the backend for PDF, per-page JPEG, and native OS Print. Every
// text op outside WinAnsi (all 22 scripts + RTL) and every text identity plate
// is rasterized at high DPI via `text.js` so screen and paper match identically.

import { invoke, listen, previewVariantId } from '../library-bridge.js';
import { flushDevelopAutosave, openNativePrintDialog } from '../print-sheet.svelte.js';
import { wantFacts } from './photos.svelte.js';
import { composePage, planSheets } from './sheet.js';
import { directionOf, drawText, printFontReady } from './text.js';

const WIN_ANSI_EXTRA = new Set([
  '€', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', 'Ž',
  '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', 'ž', 'Ÿ',
]);

// The first few finish together, after a decode each: no pace to read yet.
const ENOUGH_TO_ESTIMATE = 6;

function isWinAnsi(text) {
  for (const ch of text) {
    const code = ch.codePointAt(0);
    if ((code >= 0x20 && code <= 0x7e) || (code >= 0xa0 && code <= 0xff)) continue;
    if (WIN_ANSI_EXTRA.has(ch)) continue;
    return false;
  }
  return true;
}

/// Build the complete page ops for every page in the job, rasterizing non-WinAnsi
/// / RTL text at 600 dpi (PDF) or target DPI (JPEG/Print).
export async function buildPrintRequest({ doc, mode, output, fileStem, about }) {
  const { settings, items, copies } = doc;
  const printed = items.filter((item) => item.on);
  await Promise.all([printFontReady, wantFacts(printed, settings)]);

  const plan = planSheets(settings, printed, copies);
  const textDpi = mode === 'pdf' ? 600 : typeof settings.output.dpi === 'number' ? settings.output.dpi : 300;
  const textCache = new Map();
  const rasterize = (line, size, turn = 0) => {
    const key = `${line}|${size.toFixed(3)}|${textDpi}|${turn}`;
    let cached = textCache.get(key);
    if (!cached) {
      cached = drawText(line, size, textDpi, turn);
      textCache.set(key, cached);
    }
    return cached;
  };

  const pages = [];
  const usedKeys = new Set();
  for (let number = 0; number < plan.count; number += 1) {
    const composed = composePage(settings, plan, number, about);
    const ops = composed.ops.map((op) => {
      if (op.t === 'photo') {
        usedKeys.add(op.key);
        return op;
      }
      if (op.t === 'text') {
        const clean = op.text.normalize('NFC');
        const needsRaster = mode !== 'pdf' || !isWinAnsi(clean) || directionOf(clean) === 'rtl';
        return {
          ...op,
          text: clean,
          png: clean && needsRaster ? rasterize(clean, op.size, 0) : null,
        };
      }
      if (op.t === 'plate' && op.kind === 'text') {
        const clean = op.text.normalize('NFC');
        return {
          ...op,
          text: clean,
          png: clean ? rasterize(clean, op.size ?? op.height * 0.72, op.turn) : null,
        };
      }
      return op;
    });
    pages.push({ width: composed.width, height: composed.height, ops });
  }

  const photos = printed
    .filter((item) => usedKeys.has(item.key))
    .map((item) => ({
      key: item.key,
      path: item.asset.path,
      variantId: previewVariantId(item.asset),
    }));

  return {
    mode,
    pages,
    photos,
    outputOptions: {
      dpi: typeof settings.output.dpi === 'number' ? settings.output.dpi : null,
      sharpen: settings.output.sharpen,
      media: settings.output.media,
      profile: settings.output.profile,
      intent: settings.output.intent,
      blackPoint: settings.output.blackPoint,
      embed: settings.output.embed,
      brightness: settings.output.brightness,
      contrast: settings.output.contrast,
      quality: settings.output.quality,
      watermark: settings.watermark,
    },
    output: output || null,
    fileStem: fileStem || '',
  };
}

/// Flush develop autosave, run `print_sheet_write` with live progress, and
/// launch the dedicated OS print window when `mode === 'print'`.
export async function runPrintJob({ doc, mode, output = null, fileStem = '', about, onprogress }) {
  await flushDevelopAutosave();
  const request = await buildPrintRequest({ doc, mode, output, fileStem, about });
  let shown = null;
  const stop = await listen('print-sheet-progress', ({ payload }) => {
    const next = payload.stage !== shown?.stage;
    const since = next ? performance.now() : shown.since;
    // Photos develop side by side, and an earlier count can arrive last.
    const completed = next ? payload.completed : Math.max(shown.completed, payload.completed);
    const perItem = completed ? (performance.now() - since) / completed : 0;
    shown = {
      stage: payload.stage,
      since,
      completed,
      total: payload.total,
      currentFile: payload.currentFile,
      secondsLeft: completed >= ENOUGH_TO_ESTIMATE ? ((payload.total - completed) * perItem) / 1000 : 0,
    };
    onprogress?.(shown);
  });
  try {
    const report = await invoke('print_sheet_write', { request });
    if (mode === 'print') {
      await openNativePrintDialog();
    }
    return report;
  } finally {
    stop?.();
  }
}
