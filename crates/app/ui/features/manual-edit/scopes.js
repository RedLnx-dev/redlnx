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

import { admitsScopeReadout } from './scope-readout.js';

const scopeListeners = new Set();
const vectorscopePalettes = new Map();
let lastScopes = null;

export function normaliseHistogram(counts, { smooth = true, peak = 0, gain = 1 } = {}) {
  const out = new Float32Array(counts.length);
  let maximum = peak;
  for (let i = 0; i < counts.length; i += 1) {
    const value = smooth
      ? ((counts[i - 1] ?? counts[i]) + 2 * counts[i] + (counts[i + 1] ?? counts[i])) / 4
      : counts[i];
    out[i] = value;
    maximum = Math.max(maximum, value);
  }
  if (maximum > 0) {
    for (let i = 0; i < out.length; i += 1) out[i] = Math.min(1, out[i] * gain / maximum);
  }
  return out;
}

export function histogramPeak(histogram, channels) {
  let peak = 0;
  for (const channel of channels) {
    const values = histogram?.[channel];
    if (!values) continue;
    for (let i = 0; i < values.length; i += 1) {
      const smoothed = ((values[i - 1] ?? values[i]) + 2 * values[i] + (values[i + 1] ?? values[i])) / 4;
      peak = Math.max(peak, smoothed);
    }
  }
  return peak;
}

function filledCurve(ctx, values, width, height, colour, top = 0, alpha = 0.36) {
  const bottom = top + height;
  ctx.beginPath();
  ctx.moveTo(0, bottom);
  for (let i = 0; i < values.length; i += 1) {
    ctx.lineTo((i / (values.length - 1)) * width, bottom - values[i] * height);
  }
  ctx.lineTo(width, bottom);
  ctx.closePath();
  ctx.fillStyle = `rgb(${colour.join(' ')})`;
  ctx.strokeStyle = ctx.fillStyle;
  ctx.globalAlpha = alpha;
  ctx.fill();
  ctx.globalAlpha = Math.min(1, alpha * 2.2);
  ctx.stroke();
  ctx.globalAlpha = 1;
}

export function drawHistogram(ctx, histogram, options) {
  const {
    width,
    height,
    channels,
    colours,
    gain = 1,
    values = null,
    layout = 'overlay',
    alpha = 0.1,
  } = options;
  ctx.clearRect(0, 0, width, height);
  if (!histogram) return;
  ctx.save();
  if (layout === 'overlay' && channels.length > 1) ctx.globalCompositeOperation = 'screen';
  const peak = histogramPeak(histogram, channels);
  channels.forEach((channel, index) => {
    const normalized = values?.[channel]
      ?? normaliseHistogram(histogram[channel], { peak, gain });
    if (layout === 'channels') {
      const section = height / channels.length;
      filledCurve(ctx, normalized, width, section, colours[index], index * section, alpha);
    } else {
      filledCurve(ctx, normalized, width, height, colours[index], 0, alpha);
    }
  });
  ctx.restore();
}

function densityAlpha(value, peak, gain) {
  if (!value || !peak) return 0;
  return Math.min(1, Math.log1p(value * gain) / Math.log1p(peak * gain));
}

function reusableImageData(ctx, current, width, height) {
  if (current?.width === width && current?.height === height) return current;
  return ctx.createImageData(width, height);
}

function densityLookup(current, peak, gain, maximum = peak) {
  const length = Math.ceil(Math.max(peak, maximum)) + 1;
  if (current?.peak === peak && current.gain === gain && current.values.length >= length) return current;
  const lookup = current?.values.length === length ? current.values : new Uint8ClampedArray(length);
  const scale = Math.log1p(peak * gain);
  lookup[0] = 0;
  for (let value = 1; value < length; value += 1) {
    lookup[value] = (Math.log1p(value * gain) / scale) * 255;
  }
  return { values: lookup, peak, gain };
}

function vectorscopePalette(size, neutral) {
  const key = `${size}:${neutral.join(',')}`;
  if (vectorscopePalettes.has(key)) return vectorscopePalettes.get(key);
  const palette = new Uint8ClampedArray(size * size * 3);
  for (let index = 0; index < size * size; index += 1) {
    const column = index % size;
    const row = Math.floor(index / size);
    const cb = column / (size - 1) - 0.5;
    const cr = 0.5 - row / (size - 1);
    const r = 0.5 + 1.5748 * cr;
    const b = 0.5 + 1.8556 * cb;
    const g = (0.5 - 0.2126 * r - 0.0722 * b) / 0.7152;
    const low = Math.min(r, g, b);
    const shifted = [r - low, g - low, b - low];
    const high = Math.max(shifted[0], shifted[1], shifted[2], 1e-6);
    const chroma = Math.min(1, Math.hypot(cb, cr) * 3.2);
    for (let channel = 0; channel < 3; channel += 1) {
      palette[index * 3 + channel] = neutral[channel] * (1 - chroma)
        + 255 * shifted[channel] / high * chroma;
    }
  }
  vectorscopePalettes.set(key, palette);
  return palette;
}

export function drawWaveform(ctx, waveform, options) {
  const { width, height, parade = false, gain = 1, colours, scratch } = options;
  const channels = ['r', 'g', 'b'];
  if (!waveform) {
    ctx.clearRect(0, 0, width, height);
    return options.cache ?? null;
  }
  const sourceWidth = waveform.columns;
  const sourceHeight = waveform.bins;
  if (scratch.canvas.width !== sourceWidth || scratch.canvas.height !== sourceHeight) {
    scratch.canvas.width = sourceWidth;
    scratch.canvas.height = sourceHeight;
  }
  const image = reusableImageData(scratch.context, options.cache?.imageData, sourceWidth, sourceHeight);
  let peak = 0;
  for (const channel of channels) {
    const values = waveform[channel];
      for (let i = 0; i < values.length; i += 1) peak = Math.max(peak, values[i]);
  }
  const pixels = options.pixelsCovered || 1;
  const previous = options.cache?.normalization;
  let stablePeak = peak;
  if (previous?.source === waveform) stablePeak = previous.peak;
  else if (previous?.peak && peak) {
    const scaled = previous.peak * pixels / previous.pixels;
    stablePeak = peak >= scaled * 0.8 && peak <= scaled * 1.25
      ? scaled : scaled + (peak - scaled) * 0.2;
  }
  const normalization = { source: waveform, peak: stablePeak, pixels };
  const density = densityLookup(options.cache?.density, stablePeak, gain, peak);
  const lookup = density.values;
  ctx.clearRect(0, 0, width, height);
  const output = new Uint32Array(image.data.buffer, image.data.byteOffset, image.data.byteLength / 4);
  if (parade) {
    channels.forEach((channel, segment) => {
      const colour = colours[channel];
      for (let column = 0; column < sourceWidth; column += 1) {
        const base = column * sourceHeight;
        for (let bin = 0; bin < sourceHeight; bin += 1) {
          const density = lookup[waveform[channel][base + bin]];
          const target = (sourceHeight - 1 - bin) * sourceWidth + column;
          output[target] = density << 24
            | Math.round((colour[2] * density) / 255) << 16
            | Math.round((colour[1] * density) / 255) << 8
            | Math.round((colour[0] * density) / 255);
        }
      }
      scratch.context.putImageData(image, 0, 0);
      ctx.drawImage(scratch.canvas, segment * width / 3, 0, width / 3, height);
    });
  } else {
    for (let column = 0; column < sourceWidth; column += 1) {
      const base = column * sourceHeight;
      for (let bin = 0; bin < sourceHeight; bin += 1) {
        const r = lookup[waveform.r[base + bin]];
        const g = lookup[waveform.g[base + bin]];
        const b = lookup[waveform.b[base + bin]];
        const target = (sourceHeight - 1 - bin) * sourceWidth + column;
        output[target] = Math.max(r, g, b) << 24
          | Math.min(255, Math.round((colours.r[2] * r + colours.g[2] * g + colours.b[2] * b) / 255)) << 16
          | Math.min(255, Math.round((colours.r[1] * r + colours.g[1] * g + colours.b[1] * b) / 255)) << 8
          | Math.min(255, Math.round((colours.r[0] * r + colours.g[0] * g + colours.b[0] * b) / 255));
      }
    }
    scratch.context.putImageData(image, 0, 0);
    ctx.drawImage(scratch.canvas, 0, 0, width, height);
  }
  return { imageData: image, density, normalization };
}

/// The Cb (x) and Cr (y) of a Rec.709 colour.
export function chromaTarget(rgb) {
  const [r, g, b] = rgb;
  const y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  return {
    x: (b - y) / (2 * (1 - 0.0722)),
    y: (r - y) / (2 * (1 - 0.2126)),
  };
}

export const VECTOR_TARGETS = Object.freeze([
  ['R', [1, 0, 0]],
  ['M', [1, 0, 1]],
  ['B', [0, 0, 1]],
  ['C', [0, 1, 1]],
  ['G', [0, 1, 0]],
  ['Y', [1, 1, 0]],
].map(([label, rgb]) => ({ label, ...chromaTarget(rgb) })));

/// Where the vectorscope sits in a `width x height` canvas: its centre, the
/// radius of its outer ring and the side it fits in. A Cb or Cr of 0.5 lies
/// VECTORSCOPE_EXTENT rings from the centre.
export function vectorscopeFrame(width, height) {
  const side = Math.min(width, height);
  return { cx: width / 2, cy: height / 2, radius: side * 0.43, side };
}

export const VECTORSCOPE_EXTENT = 1.08;

/// The vectorscope's colours from the theme tokens.
export function vectorscopeColours() {
  return {
    gridColour: cssToken('--accent-yellow', ''),
    signalColour: cssRgb(cssToken('--text', ''), [226, 232, 241]),
    targetColours: {
      R: cssToken('--slider-swatch-red', ''),
      M: cssToken('--slider-swatch-magenta', ''),
      B: cssToken('--slider-swatch-blue', ''),
      C: cssToken('--slider-swatch-aqua', ''),
      G: cssToken('--slider-swatch-green', ''),
      Y: cssToken('--slider-swatch-yellow', ''),
    },
    skinToneGuideColour: cssToken('--slider-swatch-orange', ''),
  };
}

export function cssToken(name, fallback) {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

/// A `#rrggbb` or `rgb()` colour as [r, g, b] 0..255; `fallback` otherwise.
export function cssRgb(value, fallback) {
  const match = value.match(/(?:#([0-9a-f]{6}))|(?:rgb\(\s*(\d+)\D+(\d+)\D+(\d+))/i);
  if (match?.[1]) return [0, 2, 4].map((offset) => parseInt(match[1].slice(offset, offset + 2), 16));
  if (match?.[2]) return [Number(match[2]), Number(match[3]), Number(match[4])];
  return fallback;
}

/// The rings, the axes, the skin tone guide and the colour targets; returns
/// the frame they were drawn in.
export function drawVectorscopeGraticule(ctx, options) {
  const {
    width,
    height,
    gridColour,
    targetColours = {},
    showSkinToneGuide = false,
    skinToneGuideColour = gridColour,
  } = options;
  const frame = vectorscopeFrame(width, height);
  const { cx, cy, radius, side } = frame;
  ctx.save();
  ctx.strokeStyle = gridColour;
  ctx.fillStyle = gridColour;
  ctx.globalAlpha = 0.24;
  ctx.lineWidth = Math.max(1, side * 0.003);
  for (const fraction of [0.25, 0.5, 0.75, 1]) {
    ctx.beginPath();
    ctx.arc(cx, cy, radius * fraction, 0, Math.PI * 2);
    ctx.stroke();
  }
  ctx.beginPath();
  ctx.moveTo(cx - radius, cy);
  ctx.lineTo(cx + radius, cy);
  ctx.moveTo(cx, cy - radius);
  ctx.lineTo(cx, cy + radius);
  ctx.stroke();
  if (showSkinToneGuide) {
    const angle = 123 * Math.PI / 180;
    const dx = Math.cos(angle) * radius;
    const dy = Math.sin(angle) * radius;
    ctx.strokeStyle = skinToneGuideColour;
    ctx.globalAlpha = 0.86;
    ctx.setLineDash([side * 0.014, side * 0.009]);
    ctx.beginPath();
    ctx.moveTo(cx + dx * 0.08, cy - dy * 0.08);
    ctx.lineTo(cx + dx * 0.96, cy - dy * 0.96);
    ctx.stroke();
    ctx.setLineDash([]);
  }
  ctx.globalAlpha = 0.68;
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  for (const target of VECTOR_TARGETS) {
    const x = cx + target.x * radius * 1.75;
    const y = cy - target.y * radius * 1.75;
    ctx.strokeStyle = targetColours[target.label] ?? gridColour;
    ctx.fillStyle = targetColours[target.label] ?? gridColour;
    ctx.globalAlpha = 0.22;
    ctx.beginPath();
    ctx.moveTo(cx + (x - cx) * 0.72, cy + (y - cy) * 0.72);
    ctx.lineTo(x, y);
    ctx.stroke();
    ctx.globalAlpha = 0.82;
    ctx.strokeRect(x - side * 0.02, y - side * 0.02, side * 0.04, side * 0.04);
    ctx.fillText(target.label, x, y - side * 0.04);
  }
  ctx.restore();
  return frame;
}

export function drawVectorscope(ctx, vectorscope, options) {
  const { width, height, gain = 1, signalColour, scratch } = options;
  ctx.clearRect(0, 0, width, height);
  const { cx, cy, radius } = drawVectorscopeGraticule(ctx, options);
  if (!vectorscope) return options.imageData ?? null;
  const image = reusableImageData(scratch.context, options.imageData, vectorscope.size, vectorscope.size);
  image.data.fill(0);
  let peak = 0;
  for (let i = 0; i < vectorscope.counts.length; i += 1) peak = Math.max(peak, vectorscope.counts[i]);
  const palette = vectorscopePalette(vectorscope.size, signalColour);
  for (let i = 0; i < vectorscope.counts.length; i += 1) {
    const alpha = densityAlpha(vectorscope.counts[i], peak, gain);
    const offset = i * 4;
    const colourOffset = i * 3;
    image.data[offset] = palette[colourOffset];
    image.data[offset + 1] = palette[colourOffset + 1];
    image.data[offset + 2] = palette[colourOffset + 2];
    image.data[offset + 3] = alpha * 255;
  }
  scratch.context.putImageData(image, 0, 0);
  ctx.save();
  ctx.globalCompositeOperation = 'screen';
  const extent = radius * VECTORSCOPE_EXTENT;
  ctx.drawImage(scratch.canvas, cx - extent, cy - extent, extent * 2, extent * 2);
  ctx.restore();
  return image;
}

export function onScopes(fn) {
  scopeListeners.add(fn);
  if (lastScopes) fn(lastScopes);
  return () => scopeListeners.delete(fn);
}

export function publishScopes(scopes) {
  if (!admitsScopeReadout(lastScopes, scopes)) return false;
  lastScopes = scopes;
  for (const fn of scopeListeners) fn(scopes);
  return true;
}

export function clearScopes() {
  lastScopes = null;
  for (const fn of scopeListeners) fn(null);
}
