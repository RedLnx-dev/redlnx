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

// The text of a print sheet. The webview shapes it, in any script and with the
// fonts of the system behind the app's own: the same line stands on screen and
// on paper. The PDF writes as text what the bundled font holds; the rest, and
// all of a JPEG, goes as a picture of the line made here.

import { mmToPixels } from './units.js';

/// The weight and family the PDF embeds.
export const PRINT_FONT = '"Instrument Sans", system-ui, sans-serif';
const WEIGHT = 600;
const MEASURE_PX = 100;
const RTL = /[\u{590}-\u{8ff}\u{fb1d}-\u{fdff}\u{fe70}-\u{feff}]/u;
const LETTER = /\p{L}/u;

let ruler = null;
const widths = new Map();

export const directionOf = (line) => (RTL.test(line.match(LETTER)?.[0] ?? '') ? 'rtl' : 'ltr');

function setFont(context, px) {
  context.font = `${WEIGHT} ${px}px ${PRINT_FONT}`;
  // The PDF sets the line by the advances of the glyphs alone.
  context.fontKerning = 'none';
}

/// Measures taken before the font arrived are of another one.
export const printFontReady = document.fonts
  .load(`${WEIGHT} ${MEASURE_PX}px "Instrument Sans"`)
  .then(() => widths.clear())
  .catch(() => {});

export function textWidth(line, size) {
  let width = widths.get(line);
  if (width === undefined) {
    if (!ruler) {
      ruler = document.createElement('canvas').getContext('2d');
      setFont(ruler, MEASURE_PX);
    }
    width = ruler.measureText(line).width / MEASURE_PX;
    if (widths.size > 20000) widths.clear();
    widths.set(line, width);
  }
  return width * size;
}

/// `line` cut to `width` with an ellipsis.
export function fitText(line, width, size) {
  const whole = line.replace(/\s+/g, ' ').trim().normalize('NFC');
  if (textWidth(whole, size) <= width) return whole;
  const letters = [...whole];
  let low = 0;
  let high = letters.length;
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (textWidth(`${letters.slice(0, middle).join('')}…`, size) <= width) low = middle;
    else high = middle - 1;
  }
  return low ? `${letters.slice(0, low).join('').trimEnd()}…` : '';
}

/// A picture of `line` at `dpi`, black on nothing, turned by quarters
/// counterclockwise: its PNG in base 64 and its size in millimetres. The
/// middle of the line, on its baseline, is the middle of the picture.
export function drawText(line, size, dpi, turn = 0) {
  const px = mmToPixels(size, dpi);
  const width = Math.ceil(mmToPixels(textWidth(line, size), dpi) + px);
  const height = Math.ceil(px * 2.2);
  const canvas = document.createElement('canvas');
  [canvas.width, canvas.height] = turn % 2 ? [height, width] : [width, height];
  const context = canvas.getContext('2d');
  context.translate(canvas.width / 2, canvas.height / 2);
  context.rotate((-turn * Math.PI) / 2);
  setFont(context, px);
  context.textAlign = 'center';
  context.textBaseline = 'alphabetic';
  context.direction = directionOf(line);
  context.fillText(line, 0, 0);
  const mm = (pixels) => (pixels / dpi) * 25.4;
  return {
    png: canvas.toDataURL('image/png').split(',')[1],
    width: mm(canvas.width),
    height: mm(canvas.height),
  };
}
