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

import { effects } from './effects.js';
import { MAX_AXES, PRELUDE, TEXT_CHARS, VERTEX } from './glsl.js';
import { MARK_SDF_PX, WORD_PARTS, WORD_TEX } from './mark.js';

export const DEFAULTS = Object.freeze({
  density: 54, size: 2.3, speed: 42, chaos: 45, glow: 40, opacity: 90,
  scale: 100, angle: 0, color: '#ed4355', blend: 'normal', seed: 42,
});
export const LIMITS = Object.freeze({
  density: [10, 100], size: [0.4, 3.5], speed: [0, 150], chaos: [0, 100], glow: [0, 100],
  opacity: [0, 100], scale: [50, 200], angle: [-90, 90], seed: [1, 999999],
});
export const BLENDS = Object.freeze(['normal', 'screen', 'soft-light', 'multiply']);
// Seconds of effect time per real second at speed 40 ("1×"). One knob for how lively every effect is.
export const TIME_SCALE = 0.55;

/// Effect time advance for a real-time step in milliseconds.
export function effectTime(ms, speed) {
  return (ms / 1000) * (speed / 40) * TIME_SCALE;
}

const UNIFORMS = ['u_res', 'u_time', 'u_cell', 'u_radius', 'u_chaos', 'u_glow', 'u_density', 'u_dpr', 'u_scale', 'u_angle', 'u_seed', 'u_opacity', 'u_color', 'u_mark', 'u_word0', 'u_word1', 'u_markSdf', 'u_wordSdf0', 'u_wordSdf1', 'u_count', 'u_values', 'u_labels', 'u_ghostCount', 'u_ghostValues', 'u_image', 'u_imageSize'];
const SAMPLERS = ['u_mark', 'u_word0', 'u_word1', 'u_markSdf', 'u_wordSdf0', 'u_wordSdf1'];
// Texture unit of the image a surface draws (setImage), after the logo's.
const IMAGE_UNIT = SAMPLERS.length;
const MARK_PX = 512;
// The effects that sample the logo textures.
const LOGO_SECTIONS = new Set(['logo', 'wordmark']);
let logoPixels = null;

export function effectById(id) {
  return effects.find((effect) => effect.id === id) ?? effects[0];
}

// A catalogue id, or an effect object from outside the catalogue (surfaces.js).
function effectOf(effect) {
  return typeof effect === 'string' ? effectById(effect) : effect;
}

// RGBA pixels of one logo texture file, relative to the page (index.html and launcher.html).
async function pixels(name) {
  const response = await fetch(`./assets/motion/${name}.webp`);
  if (!response.ok) throw new Error(`${name}.webp: ${response.status}`);
  const image = await createImageBitmap(await response.blob(), { colorSpaceConversion: 'none' });
  const canvas = document.createElement('canvas');
  canvas.width = image.width;
  canvas.height = image.height;
  const context = canvas.getContext('2d', { willReadFrequently: true });
  context.drawImage(image, 0, 0);
  image.close();
  return context.getImageData(0, 0, canvas.width, canvas.height).data;
}

// The wordmark files hold part p in channel p % 3 of band p / 3 (256 rows each); the prelude
// samples part p in channel p % 4 of texture p >> 2.
function unband(bands) {
  const [w, h] = WORD_TEX;
  const out = [new Uint8Array(w * h * 4), new Uint8Array(w * h * 4)];
  WORD_PARTS.forEach((_, p) => {
    const from = Math.floor(p / 3) * w * h * 4 + (p % 3);
    const to = out[p >> 2];
    for (let k = 0; k < w * h; k++) to[k * 4 + (p & 3)] = bands[from + k * 4];
  });
  return out;
}

/// The six logo textures in SAMPLERS order as [pixels, width, height, mipmaps], decoded once per
/// page. Precomputed artwork and distance fields in lossless WebP (lossy breaks the fields;
/// computing at runtime blocked the main thread ~550 ms). No data in alpha: browsers may
/// premultiply it.
export function logoTextures() {
  logoPixels ??= Promise.all(['mark', 'mark-sdf', 'word-mask', 'word-sdf'].map(pixels)).then(([mark, markSdf, wordMask, wordSdf]) => {
    const [w, h] = WORD_TEX;
    const masks = unband(wordMask);
    const sdf = unband(wordSdf);
    return [[mark, MARK_PX, MARK_PX, true], [masks[0], w, h, true], [masks[1], w, h, true],
      [markSdf, MARK_SDF_PX, MARK_SDF_PX, false], [sdf[0], w, h, false], [sdf[1], w, h, false]];
  });
  return logoPixels;
}

// Uploads RGBA8 pixels to the bound texture: mipmapped for the colour and coverage textures, plain
// linear for distance fields (a blurred distance is no longer a distance).
function upload(gl, source, w, h, mipmaps) {
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, source);
  if (mipmaps) gl.generateMipmap(gl.TEXTURE_2D);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, mipmaps ? gl.LINEAR_MIPMAP_LINEAR : gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
}

export function cleanSettings(input = {}) {
  const out = { ...DEFAULTS };
  for (const [key, [min, max]] of Object.entries(LIMITS)) {
    const value = input[key];
    if (typeof value === 'number' && Number.isFinite(value)) out[key] = Math.min(max, Math.max(min, value));
  }
  if (typeof input.color === 'string' && /^#[0-9a-f]{6}$/i.test(input.color)) out.color = input.color.toLowerCase();
  if (BLENDS.includes(input.blend)) out.blend = input.blend;
  // Data series for the data-driven effects: 3 to MAX_AXES values in 0..1 (0.5 is neutral, as in
  // RedLnx's ToneFingerprintRadar) and up to four characters of label per value.
  if (Array.isArray(input.values) && input.values.length >= 3) {
    out.values = input.values.slice(0, MAX_AXES).map((v) => (typeof v === 'number' && Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0.5));
  }
  if (Array.isArray(input.ghostValues) && input.ghostValues.length >= 3) {
    out.ghostValues = input.ghostValues.slice(0, MAX_AXES).map((v) => (typeof v === 'number' && Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0.5));
  }
  if (Array.isArray(input.labels)) {
    out.labels = input.labels.slice(0, MAX_AXES).map((label) => (typeof label === 'string' ? [...label.toUpperCase()].filter((c) => TEXT_CHARS.includes(c)).join('').trim().slice(0, 4) : ''));
  }
  return out;
}

// A label as one int: four TEXT_CHARS indices, six bits each, first character lowest.
function packLabel(label = '') {
  let v = 0;
  for (let k = 0; k < 4; k++) v |= Math.max(TEXT_CHARS.indexOf(label[k] ?? ' '), 0) << (6 * k);
  return v;
}

function rgb(hex) {
  return [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
}

const CONTEXT = { alpha: true, premultipliedAlpha: true, antialias: false, depth: false, stencil: false };

// Starts a compile without waiting for its result.
function issue(gl, type, source) {
  const shader = gl.createShader(type);
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  return shader;
}

function compile(gl, type, source) {
  const shader = issue(gl, type, source);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(shader);
    gl.deleteShader(shader);
    throw new Error(log || 'shader compile failed');
  }
  return shader;
}

// `head` is optional top-level GLSL (functions, globals) that the effect body calls.
function fragmentSource(effect) {
  return `${PRELUDE}\n${effect.head ? `${effect.head}\n` : ''}vec2 effect(vec2 p, vec2 uv, float t) {${effect.glsl}\n}\n`;
}

// Starts a link without waiting for its result. Renderer and warm-up link the same sources with
// the same bindings, so the browser's shader cache serves one with the other's work.
function link(gl, vertex, fragment) {
  const handle = gl.createProgram();
  gl.attachShader(handle, vertex);
  gl.attachShader(handle, fragment);
  gl.bindAttribLocation(handle, 0, 'a_pos');
  gl.linkProgram(handle);
  return handle;
}

/// Compile the programs of `ids` in a throwaway context so a later overlay hits the shader cache.
/// Measured on the mapped effects, empty caches: first compile 6-85 ms (WebKitGTK 2.54), 9-76 ms
/// (Chrome); cached 1-6 ms. Also decodes the logo textures when an effect draws the logo. `ids`
/// may hold effect objects (surfaces.js).
export function warmMotion(ids) {
  const textures = ids.some((id) => LOGO_SECTIONS.has(effectOf(id).section))
    ? logoTextures().catch((error) => console.error(`[motion] logo textures: ${error.message}`))
    : null;
  const gl = document.createElement('canvas').getContext('webgl2', CONTEXT);
  if (!gl) return Promise.resolve(textures);
  const parallel = gl.getExtension('KHR_parallel_shader_compile');
  const vertex = issue(gl, gl.VERTEX_SHADER, VERTEX);
  const queue = [...new Set(ids)];
  const handles = [];
  const programs = new Promise((resolve) => {
    // Waits for every link, then releases the context. Timers of a hidden page may run once a
    // second: only this wait uses them.
    const settle = () => {
      if (parallel && handles.some((handle) => !gl.getProgramParameter(handle, parallel.COMPLETION_STATUS_KHR))) {
        setTimeout(settle, 50);
        return;
      }
      for (const handle of handles) {
        gl.getProgramParameter(handle, gl.LINK_STATUS);
        gl.deleteProgram(handle);
      }
      gl.deleteShader(vertex);
      gl.getExtension('WEBGL_lose_context')?.loseContext();
      resolve();
    };
    // One effect per task: WebKitGTK compiles while the program is issued, extension or not, so
    // the main thread is held for one shader at a time. Messages are not throttled in hidden pages.
    const channel = new MessageChannel();
    channel.port1.onmessage = () => {
      const id = queue.shift();
      if (id === undefined) {
        channel.port1.close();
        settle();
        return;
      }
      const fragment = issue(gl, gl.FRAGMENT_SHADER, fragmentSource(effectOf(id)));
      handles.push(link(gl, vertex, fragment));
      gl.deleteShader(fragment);
      channel.port2.postMessage(0);
    };
    channel.port2.postMessage(0);
  });
  return Promise.all([programs, textures]);
}

/// WebGL2 renderer for any effect; programs compile lazily. Null without WebGL2. Logo textures
/// load on first use; `onReady` fires after upload so a still frame can repaint. `setImage` sets
/// u_image (mipmapped) and u_imageSize (0 without one).
export function createRenderer(canvas, { onReady } = {}) {
  const gl = canvas.getContext('webgl2', CONTEXT);
  if (!gl) return null;
  let disposed = false;
  let logo = null;
  // One texture unit per sampler in SAMPLERS, in that order. Empty until the logo textures
  // arrive; an empty distance field reads as "far outside".
  const textures = SAMPLERS.map((name) => {
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    const empty = name.includes('Sdf') ? [255, 255, 255, 255] : [0, 0, 0, 0];
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(empty));
    return texture;
  });
  const vertex = compile(gl, gl.VERTEX_SHADER, VERTEX);
  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  // One triangle covering the viewport.
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const programs = new Map();
  const values = new Float32Array(MAX_AXES);
  const ghostValues = new Float32Array(MAX_AXES);
  const labels = new Int32Array(MAX_AXES);
  const image = { texture: gl.createTexture(), width: 0, height: 0 };
  gl.bindTexture(gl.TEXTURE_2D, image.texture);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));

  /// Uploads an ImageBitmap, image or canvas for the surfaces; null clears it.
  function setImage(source) {
    if (gl.isContextLost()) return;
    gl.activeTexture(gl.TEXTURE0 + IMAGE_UNIT);
    gl.bindTexture(gl.TEXTURE_2D, image.texture);
    if (source) upload(gl, source, source.width, source.height, true);
    else gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
    image.width = source?.width ?? 0;
    image.height = source?.height ?? 0;
  }

  function program(effect) {
    if (programs.has(effect.id)) return programs.get(effect.id);
    let entry = null;
    try {
      const fragment = compile(gl, gl.FRAGMENT_SHADER, fragmentSource(effect));
      const handle = link(gl, vertex, fragment);
      gl.deleteShader(fragment);
      if (!gl.getProgramParameter(handle, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(handle) || 'link failed');
      entry = { handle, uniforms: Object.fromEntries(UNIFORMS.map((name) => [name, gl.getUniformLocation(handle, name)])) };
    } catch (error) {
      console.error(`[motion] ${effect.id}: ${error.message}`);
    }
    programs.set(effect.id, entry);
    return entry;
  }

  function loadLogo() {
    logo ??= logoTextures().then((sources) => {
      if (disposed || gl.isContextLost()) return;
      sources.forEach(([source, w, h, mipmaps], i) => {
        gl.bindTexture(gl.TEXTURE_2D, textures[i]);
        upload(gl, source, w, h, mipmaps);
      });
      onReady?.();
    }).catch((error) => console.error(`[motion] logo textures: ${error.message}`));
  }

  /// Draws one frame of `id`, a catalogue id or an effect object; `time` is effect time in
  /// seconds (already scaled by speed). Returns false when the effect failed to compile.
  function draw(id, settings, time, width, height, dpr) {
    if (gl.isContextLost()) return false;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    gl.viewport(0, 0, width, height);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const effect = effectOf(id);
    if (LOGO_SECTIONS.has(effect.section)) loadLogo();
    const entry = program(effect);
    if (!entry) return false;
    const s = settings;
    const u = entry.uniforms;
    gl.useProgram(entry.handle);
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.uniform2f(u.u_res, width, height);
    gl.uniform1f(u.u_time, time);
    // Same mapping as the original SVG lab: density sets the grid pitch in CSS pixels.
    gl.uniform1f(u.u_cell, 34 - s.density * 0.265);
    gl.uniform1f(u.u_radius, s.size);
    gl.uniform1f(u.u_chaos, s.chaos / 100);
    gl.uniform1f(u.u_glow, s.glow / 100);
    gl.uniform1f(u.u_density, (s.density - 10) / 90);
    gl.uniform1f(u.u_dpr, dpr);
    gl.uniform1f(u.u_scale, s.scale / 100);
    gl.uniform1f(u.u_angle, (s.angle * Math.PI) / 180);
    gl.uniform1f(u.u_seed, s.seed % 1000);
    gl.uniform1f(u.u_opacity, s.opacity / 100);
    gl.uniform3f(u.u_color, ...rgb(s.color));
    const count = s.values?.length ?? 0;
    values.fill(0.5);
    labels.fill(0);
    for (let i = 0; i < count; i++) {
      values[i] = s.values[i];
      labels[i] = packLabel(s.labels?.[i]);
    }
    gl.uniform1i(u.u_count, count);
    gl.uniform1fv(u.u_values, values);
    gl.uniform1iv(u.u_labels, labels);
    const ghostCount = s.ghostValues?.length ?? 0;
    ghostValues.fill(0.5);
    for (let i = 0; i < ghostCount; i++) ghostValues[i] = s.ghostValues[i];
    if (u.u_ghostCount) gl.uniform1i(u.u_ghostCount, ghostCount);
    if (u.u_ghostValues) gl.uniform1fv(u.u_ghostValues, ghostValues);
    textures.forEach((texture, unit) => {
      gl.activeTexture(gl.TEXTURE0 + unit);
      gl.bindTexture(gl.TEXTURE_2D, texture);
    });
    SAMPLERS.forEach((name, unit) => gl.uniform1i(u[name], unit));
    if (u.u_image) {
      gl.activeTexture(gl.TEXTURE0 + IMAGE_UNIT);
      gl.bindTexture(gl.TEXTURE_2D, image.texture);
      gl.uniform1i(u.u_image, IMAGE_UNIT);
      gl.uniform2f(u.u_imageSize, image.width, image.height);
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    return true;
  }

  function dispose() {
    disposed = true;
    for (const entry of programs.values()) if (entry) gl.deleteProgram(entry.handle);
    programs.clear();
    gl.deleteShader(vertex);
    gl.deleteBuffer(buffer);
    for (const texture of textures) gl.deleteTexture(texture);
    gl.deleteTexture(image.texture);
    // Frees the context now rather than at garbage collection: browsers keep about 16.
    gl.getExtension('WEBGL_lose_context')?.loseContext();
  }

  return { canvas, gl, draw, setImage, dispose };
}
