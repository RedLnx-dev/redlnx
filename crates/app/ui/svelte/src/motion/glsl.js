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

import { MARK_SDF_PX, SDF_RANGE, WORD_PARTS, WORD_TEX, wordUV } from './mark.js';

const wordPivots = WORD_PARTS.map((part) => `vec2(${wordUV(part.centre).map((v) => v.toFixed(5)).join(', ')})`).join(', ');
const wordRed = WORD_PARTS.map((part) => (part.red ? '1.0' : '0.0')).join(', ');

// Data-driven effects (Tone fingerprint) read up to MAX_AXES values and four-character labels.
export const MAX_AXES = 16;
// Characters the 5x7 font draws; a label character is its index here.
export const TEXT_CHARS = ' ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-+.';
// One glyph per TEXT_CHARS entry, seven rows from the top, '#' is ink.
const FONT_5X7 = [
  '..... ..... ..... ..... ..... ..... .....',
  '.###. #...# #...# #...# ##### #...# #...#', '####. #...# #...# ####. #...# #...# ####.',
  '.###. #...# #.... #.... #.... #...# .###.', '###.. #..#. #...# #...# #...# #..#. ###..',
  '##### #.... #.... ####. #.... #.... #####', '##### #.... #.... ####. #.... #.... #....',
  '.###. #...# #.... #.### #...# #...# .####', '#...# #...# #...# ##### #...# #...# #...#',
  '.###. ..#.. ..#.. ..#.. ..#.. ..#.. .###.', '..### ...#. ...#. ...#. ...#. #..#. .##..',
  '#...# #..#. #.#.. ##... #.#.. #..#. #...#', '#.... #.... #.... #.... #.... #.... #####',
  '#...# ##.## #.#.# #.#.# #...# #...# #...#', '#...# #...# ##..# #.#.# #..## #...# #...#',
  '.###. #...# #...# #...# #...# #...# .###.', '####. #...# #...# ####. #.... #.... #....',
  '.###. #...# #...# #...# #.#.# #..#. .##.#', '####. #...# #...# ####. #.#.. #..#. #...#',
  '.#### #.... #.... .###. ....# ....# ####.', '##### ..#.. ..#.. ..#.. ..#.. ..#.. ..#..',
  '#...# #...# #...# #...# #...# #...# .###.', '#...# #...# #...# #...# #...# .#.#. ..#..',
  '#...# #...# #...# #.#.# #.#.# #.#.# .#.#.', '#...# #...# .#.#. ..#.. .#.#. #...# #...#',
  '#...# #...# .#.#. ..#.. ..#.. ..#.. ..#..', '##### ....# ...#. ..#.. .#... #.... #####',
  '.###. #...# #..## #.#.# ##..# #...# .###.', '..#.. .##.. ..#.. ..#.. ..#.. ..#.. .###.',
  '.###. #...# ....# ...#. ..#.. .#... #####', '##### ...#. ..#.. ...#. ....# #...# .###.',
  '...#. ..##. .#.#. #..#. ##### ...#. ...#.', '##### #.... ####. ....# ....# #...# .###.',
  '..##. .#... #.... ####. #...# #...# .###.', '##### ....# ...#. ..#.. .#... .#... .#...',
  '.###. #...# #...# .###. #...# #...# .###.', '.###. #...# #...# .#### ....# ...#. .##..',
  '..... ..... ..... ##### ..... ..... .....', '..... ..#.. ..#.. ##### ..#.. ..#.. .....',
  '..... ..... ..... ..... ..... .##.. .##..',
];
if (FONT_5X7.length !== TEXT_CHARS.length) throw new Error('glsl.js: one 5x7 glyph per TEXT_CHARS entry');
const fontRows = FONT_5X7.flatMap((glyph) => glyph.split(' ').map((row) => parseInt(row.replace(/#/g, '1').replace(/\./g, '0'), 2)));

// Shared fragment prelude. Each effect supplies `vec2 effect(vec2 p, vec2 uv, float t)`
// returning (ink, hot): ink is coverage 0..1, hot mixes the ink colour toward white.
// `p` is CSS pixels around the canvas centre, rotated and scaled, y down; `uv` is 0..1, y down.
export const VERTEX = `#version 300 es
in vec2 a_pos;
void main() { gl_Position = vec4(a_pos, 0.0, 1.0); }
`;

export const PRELUDE = `#version 300 es
precision highp float;
precision highp int;
uniform vec2 u_res;
uniform float u_time, u_cell, u_radius, u_chaos, u_glow, u_density, u_dpr, u_scale, u_angle, u_seed, u_opacity;
uniform vec3 u_color;
uniform sampler2D u_mark, u_word0, u_word1, u_markSdf, u_wordSdf0, u_wordSdf1;
// Data series: u_count values in 0..1 (0 when the settings carry none) and their labels, four
// TEXT_CHARS indices of six bits each, first character in the lowest bits.
uniform int u_count;
uniform float u_values[${MAX_AXES}];
uniform int u_labels[${MAX_AXES}];
uniform int u_ghostCount;
uniform float u_ghostValues[${MAX_AXES}];
out vec4 outColor;
float px;
// Ink colour of the current pixel. Starts as the chosen colour; an effect may replace it.
vec3 ink_color;

float hash(vec2 p) {
  p = fract(p * vec2(123.34, 456.21) + u_seed * 0.0137);
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}
float hash1(float n) { return fract(sin(n * 12.9898 + u_seed * 0.731) * 43758.5453); }
vec2 hash2(vec2 p) { return vec2(hash(p), hash(p + 17.31)); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0)), u.x), u.y);
}
float fbm(vec2 p) {
  float v = 0.0, a = 0.5;
  for (int i = 0; i < 4; i++) { v += a * noise(p); p = p * 2.03 + 17.0; a *= 0.5; }
  return v;
}
mat2 rot(float a) { float c = cos(a), s = sin(a); return mat2(c, -s, s, c); }
float aspect() { return u_res.x / u_res.y; }
// Unit vector at angle a from 12 o'clock, clockwise on screen (y down).
vec2 clockDir(float a) { return vec2(sin(a), -cos(a)); }
// Value i of the data series, neutral 0.5 past the end.
float dataValue(int i) { return i < u_count ? u_values[i] : 0.5; }
float ghostValue(int i) { return i < u_ghostCount ? u_ghostValues[i] : 0.5; }

// Antialiased coverage of a distance field: 1 inside radius r.
float fill(float d, float r) { return smoothstep(r + px, r - px, d); }
// Cheap bloom: exponential falloff outside radius r, scaled by the glow setting. It fades out
// before 'edge' (the distance to the shape's cell border) so grid cells never show a cut.
float halo(float d, float r, float edge) {
  return u_glow * exp(-max(d - r, 0.0) / (r * 1.5 + 2.0)) * smoothstep(edge, edge * 0.55, d);
}
vec2 cellOf(vec2 p, float c, out vec2 id) { vec2 g = p / c; id = floor(g); return (fract(g) - 0.5) * c; }

float seg(vec2 p, vec2 a, vec2 b) {
  vec2 pa = p - a, ba = b - a;
  return length(pa - ba * clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0));
}
float sdBox(vec2 p, vec2 b) { vec2 d = abs(p) - b; return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0); }
// Box with one radius per corner, y down: r = (bottom-right, top-right, bottom-left, top-left).
float sdRBox(vec2 p, vec2 b, vec4 r) {
  r.xy = p.x > 0.0 ? r.xy : r.zw;
  float rr = p.y > 0.0 ? r.x : r.y;
  vec2 q = abs(p) - b + rr;
  return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - rr;
}
// The slashed zero of RedLnx's mono figures: a stadium of half size (w, h) on the stroke centre
// line, slash from upper right to lower left. x: distance to the oval line, y: to the slash.
vec2 sdZero(vec2 p, float w, float h) {
  vec2 q = vec2(abs(p.x), max(abs(p.y) - (h - w), 0.0));
  return vec2(abs(length(q) - w), seg(p, vec2(0.62 * w, -0.78 * h), vec2(-0.62 * w, 0.78 * h)));
}
// Where p sits along the same oval, 0..1, starting at the top and running anticlockwise (the
// way a pen writes a zero).
float zeroAlong(vec2 p, float w, float h) {
  float s0 = h - w, L = 4.0 * s0 + 6.2831853 * w, s;
  if (abs(p.y) <= s0) s = p.x > 0.0 ? 1.5708 * w + p.y + s0 : 4.7124 * w + 3.0 * s0 - p.y;
  else if (p.y < 0.0) { float a = atan(p.x, -(p.y + s0)); s = a >= 0.0 ? a * w : L + a * w; }
  else s = 1.5708 * w + 2.0 * s0 + atan(p.y - s0, p.x) * w;
  return fract(1.0 - s / L);
}
// The point of the oval at 'along' (as zeroAlong returns it).
vec2 zeroPoint(float along, float w, float h) {
  float s0 = h - w, L = 4.0 * s0 + 6.2831853 * w, s = (1.0 - along) * L;
  if (s < 1.5708 * w) return vec2(sin(s / w), -cos(s / w)) * w - vec2(0.0, s0);
  if (s < 1.5708 * w + 2.0 * s0) return vec2(w, s - 1.5708 * w - s0);
  if (s < 4.7124 * w + 2.0 * s0) { float a = (s - 1.5708 * w - 2.0 * s0) / w; return vec2(cos(a), sin(a)) * w + vec2(0.0, s0); }
  if (s < 4.7124 * w + 4.0 * s0) return vec2(-w, s0 - (s - 4.7124 * w - 2.0 * s0));
  float a = (s - L) / w;
  return vec2(sin(a), -cos(a)) * w - vec2(0.0, s0);
}
float easeOutBack(float x) { float c1 = 1.70158; return 1.0 + (c1 + 1.0) * pow(x - 1.0, 3.0) + c1 * pow(x - 1.0, 2.0); }
float easeOutBounce(float x) {
  const float n = 7.5625, d = 2.75;
  if (x < 1.0 / d) return n * x * x;
  if (x < 2.0 / d) { x -= 1.5 / d; return n * x * x + 0.75; }
  if (x < 2.5 / d) { x -= 2.25 / d; return n * x * x + 0.9375; }
  x -= 2.625 / d;
  return n * x * x + 0.984375;
}
// Paints colour c with coverage a over the premultiplied colour accumulated so far.
void over(inout vec4 acc, vec3 c, float a) { acc = vec4(c * a, a) + acc * (1.0 - a); }
float sdHex(vec2 p, float r) {
  const vec3 k = vec3(-0.866025404, 0.5, 0.577350269);
  p = abs(p);
  p -= 2.0 * min(dot(k.xy, p), 0.0) * k.xy;
  p -= vec2(clamp(p.x, -k.z * r, k.z * r), r);
  return length(p) * sign(p.y);
}
float sdStar5(vec2 p, float r, float rf) {
  const vec2 k1 = vec2(0.809016994375, -0.587785252292);
  const vec2 k2 = vec2(-k1.x, k1.y);
  p.x = abs(p.x);
  p -= 2.0 * max(dot(k1, p), 0.0) * k1;
  p -= 2.0 * max(dot(k2, p), 0.0) * k2;
  p.x = abs(p.x);
  p.y -= r;
  vec2 ba = rf * vec2(-k1.y, k1.x) - vec2(0.0, 1.0);
  float h = clamp(dot(p, ba) / dot(ba, ba), 0.0, r);
  return length(p - ba * h) * sign(p.y * ba.x - p.x * ba.y);
}

// Three soft lights travelling across the frame.
float blobs(vec2 uv, float t) {
  float a = aspect();
  vec2 q = vec2(uv.x * a, uv.y);
  float l = 0.0;
  for (int i = 0; i < 3; i++) {
    float fi = float(i);
    vec2 c = vec2(a * (0.5 + 0.45 * sin(t * (0.45 + 0.11 * fi) + fi * 2.1)), 0.5 + 0.45 * cos(t * (0.38 + 0.09 * fi) + fi * 1.3));
    float r = 0.26 + 0.1 * sin(t * 0.7 + fi);
    l += exp(-dot(q - c, q - c) / (r * r));
  }
  return clamp(l, 0.0, 1.0);
}

const float BAYER[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
float bayer(vec2 id) { return (BAYER[int(mod(id.y, 4.0)) * 4 + int(mod(id.x, 4.0))] + 0.5) / 16.0; }
// 8x8 Bayer threshold: bit-reversed interleave of (x ^ y, y).
float bayer8(vec2 id) {
  int x = int(mod(id.x, 8.0)), y = int(mod(id.y, 8.0)), v = 0;
  for (int b = 0; b < 3; b++) {
    int s = 2 * (2 - b);
    v |= (((x ^ y) >> b) & 1) << (s + 1);
    v |= ((y >> b) & 1) << s;
  }
  return (float(v) + 0.5) / 64.0;
}
// Interleaved gradient noise: a cheap blue-ish noise threshold, also used to break gradient banding.
float ign(vec2 v) { return fract(52.9829189 * fract(dot(v, vec2(0.06711056, 0.00583715)))); }

// Animated 0..1 tone field that the dither effects quantise.
float tone(vec2 p, vec2 uv, float t) {
  float g = 0.5 + 0.5 * sin(p.x * 0.006 + t * 0.6) * cos(p.y * 0.005 - t * 0.45);
  return clamp(mix(g, blobs(uv, t), 0.55) + u_chaos * 0.25 * (fbm(p * 0.01 + t * 0.3) - 0.5), 0.0, 1.0);
}

// Screen-space pixel grid of 'size' CSS pixels (times scale): cell index, cell centre in uv, local -0.5..0.5.
vec2 pixelGrid(vec2 uv, float size, out vec2 centre, out vec2 local) {
  vec2 cells = u_res / (size * u_dpr * u_scale);
  vec2 g = floor(uv * cells);
  centre = (g + 0.5) / cells;
  local = fract(uv * cells) - 0.5;
  return g;
}
float pixelSq(vec2 local) { return step(max(abs(local.x), abs(local.y)), 0.44); }

// Fujifilm X-Trans colour filter array: 0 green, 1 red, 2 blue.
const int CFA[36] = int[36](0, 1, 0, 0, 2, 0, 1, 0, 1, 2, 0, 2, 0, 2, 0, 0, 1, 0, 0, 1, 0, 0, 2, 0, 2, 0, 2, 1, 0, 1, 0, 1, 0, 0, 2, 0);

// 3x5 hex glyphs 0-F, row-major from the top, MSB first.
const int GLYPHS[16] = int[16](31599, 11415, 29671, 29647, 23497, 31183, 31215, 29257, 31727, 31695, 31725, 27566, 31015, 27502, 31207, 31204);
float glyph(int v, vec2 c) {
  if (c.x < 0.0 || c.x >= 3.0 || c.y < 0.0 || c.y >= 5.0) return 0.0;
  int b = int(c.y) * 3 + int(c.x);
  return float((GLYPHS[v] >> (14 - b)) & 1);
}

// The app's ASCII ramp ' .:+*#@' as 3x5 glyphs (index 0 is '.').
const int RAMP6[6] = int[6](2, 1040, 1488, 21973, 24445, 31591);
float asciiGlyph(int v, vec2 c) {
  if (c.x < 0.0 || c.x >= 3.0 || c.y < 0.0 || c.y >= 5.0) return 0.0;
  return float((RAMP6[v] >> (14 - (int(c.y) * 3 + int(c.x)))) & 1);
}

// 5x7 glyphs for TEXT_CHARS, one row of five bits per entry, MSB on the left.
const int FONT5X7[${fontRows.length}] = int[${fontRows.length}](${fontRows.join(', ')});
float char5x7(int v, vec2 c) {
  if (c.x < 0.0 || c.x >= 5.0 || c.y < 0.0 || c.y >= 7.0) return 0.0;
  return float((FONT5X7[v * 7 + int(c.y)] >> (4 - int(c.x))) & 1);
}
// Character k (0..3) of a packed label, and how many characters it has before trailing blanks.
int labelChar(int label, int k) { return (label >> (6 * k)) & 63; }
int labelLength(int label) {
  int n = 0;
  for (int k = 0; k < 4; k++) if (labelChar(label, k) != 0) n = k + 1;
  return n;
}

// RedLnx symbol texture: 512 px, mipmapped, the mark drawn in the middle 70% so every border
// texel is transparent (clamped and blurred samples never smear). The visible mark is about
// 62% of the shorter side, centred.
float markSize() { return min(u_res.x, u_res.y) / u_dpr * 0.62 / 0.7; }
vec2 markUV(vec2 p) { return p / markSize() + 0.5; }
// Signed distance to the symbol outline in CSS px, negative inside, from the distance field
// (exact at any size). c: 0 the whole mark, 1 the red parts, 2 the white parts.
float markDistC(vec2 m, int c) {
  return (texture(u_markSdf, m)[c] - 0.5) * ${(2 * SDF_RANGE).toFixed(1)} / ${MARK_SDF_PX.toFixed(1)} * markSize();
}
float markDist(vec2 m) { return markDistC(m, 0); }
// Farthest distance the field stores, in CSS px; beyond it every distance reads the same.
float markRange() { return ${(SDF_RANGE / MARK_SDF_PX).toFixed(6)} * markSize(); }
// 1 near the outline, fading to 0 before the stored range ends: wrap glows and outer lines in it.
float markReach(float d) { return smoothstep(markRange(), markRange() * 0.6, abs(d)); }
// Colour from the texture; with blur 0 the coverage comes from the distance field, so the edge
// stays crisp however large the mark is. 'blur' adds mip levels (each halves the detail) for glows.
vec4 markTex(vec2 m, float blur) {
  vec4 c = textureLod(u_mark, m, max(log2(512.0 / (markSize() * u_dpr * u_scale)), 0.0) + blur);
  if (blur < 0.01) c.a = clamp(0.5 - markDist(m) * u_dpr * u_scale, 0.0, 1.0);
  return c;
}
float markRed(vec4 m) { return step(0.12, m.r - m.g); }
// Logo colours: red parts take the chosen colour, the lynx stays white.
vec3 markInk(vec4 m) { return mix(vec3(0.94), u_color, markRed(m)); }

// Horizontal logo: part i (star, lynx, R, E, D, L, N, X) is channel i % 4 of u_word0 / u_word1.
// The texture box is ${WORD_TEX[0]}x${WORD_TEX[1]} with the logo in its middle 88%; the box spans the canvas width
// or 3.4 times its height, whichever is smaller.
const vec2 WORD_PIVOT[8] = vec2[8](${wordPivots});
const float WORD_RED[8] = float[8](${wordRed});
float wordBox() { return min(u_res.x, u_res.y * 3.4) / u_dpr; }
vec2 wordUV(vec2 p) { return vec2(p.x / wordBox() + 0.5, p.y / (wordBox() * 0.25) + 0.5); }
// Signed distance to part i in CSS px (negative inside), from its distance field.
float wordDist(int i, vec2 w) {
  vec4 d = i < 4 ? texture(u_wordSdf0, w) : texture(u_wordSdf1, w);
  return (d[i % 4] - 0.5) * ${(2 * SDF_RANGE).toFixed(1)} / ${WORD_TEX[0].toFixed(1)} * wordBox();
}
float wordReach(float d) {
  float range = ${(SDF_RANGE / WORD_TEX[0]).toFixed(6)} * wordBox();
  return smoothstep(range, range * 0.6, abs(d));
}
// Coverage of part i: crisp from the distance field at blur 0, mip-blurred otherwise.
float wordMask(int i, vec2 w, float blur) {
  if (blur < 0.01) return clamp(0.5 - wordDist(i, w) * u_dpr * u_scale, 0.0, 1.0);
  float lod = max(log2(${WORD_TEX[0]}.0 / (wordBox() * u_dpr * u_scale)), 0.0) + blur;
  vec4 a = i < 4 ? textureLod(u_word0, w, lod) : textureLod(u_word1, w, lod);
  return a[i % 4];
}
vec3 wordInk(int i) { return mix(vec3(0.94), u_color, WORD_RED[i]); }
// Part i moved by 'off' (p units), scaled by 'sc' and rotated by 'ang' around its own pivot.
float wordPart(int i, vec2 p, vec2 off, float sc, float ang, float blur) {
  vec2 box = vec2(wordBox(), wordBox() * 0.25);
  vec2 piv = (WORD_PIVOT[i] - 0.5) * box;
  return wordMask(i, wordUV(rot(ang) * (p - piv - off) / max(sc, 1e-3) + piv), blur);
}
// Distance to part i after the same transform as wordPart, in CSS px.
float wordPartDist(int i, vec2 p, vec2 off, float sc, float ang) {
  vec2 box = vec2(wordBox(), wordBox() * 0.25);
  vec2 piv = (WORD_PIVOT[i] - 0.5) * box;
  return wordDist(i, wordUV(rot(ang) * (p - piv - off) / max(sc, 1e-3) + piv)) * sc;
}
// Pivot of part i in p units.
vec2 wordPivot(int i) { return (WORD_PIVOT[i] - 0.5) * vec2(wordBox(), wordBox() * 0.25); }

// Stand-in photo for the denoise effects: sky, a ridge and textured ground, 0..1.
float photo(vec2 p) {
  float H = u_res.y / u_dpr / u_scale;
  float ridge = H * (0.06 + 0.12 * (fbm(vec2(p.x * 0.004, 1.7)) - 0.5)) - 0.08 * H * sin(p.x * 0.006);
  if (p.y < ridge) return 0.72 - 0.35 * (p.y / H + 0.5) + 0.08 * fbm(p * 0.004);
  return 0.16 + 0.28 * fbm(p * 0.02) * (1.0 - 0.4 * (p.y - ridge) / H);
}

// Colour cycling for the TRIP effects: the chosen colour at full saturation, hue-rotated by x turns.
vec3 vivid(vec3 c) {
  float lo = min(min(c.r, c.g), c.b), hi = max(max(c.r, c.g), c.b);
  return hi - lo < 0.02 ? vec3(1.0, 0.2, 0.3) : (c - lo) / (hi - lo);
}
vec3 hueShift(vec3 c, float a) {
  const vec3 k = vec3(0.57735);
  float ca = cos(a);
  return c * ca + cross(k, c) * sin(a) + k * dot(k, c) * (1.0 - ca);
}
vec3 trip(float x) { return clamp(hueShift(vivid(u_color), x * 6.2832), 0.0, 1.0); }
// Gradient tints: the chosen colour itself, hue-rotated by x turns (small x = neighbouring hues).
vec3 shade(float x) { return clamp(hueShift(u_color, x * 6.2832), 0.0, 1.0); }
// About one 8-bit step of noise: breaks banding in smooth gradients.
float deband() { return (ign(gl_FragCoord.xy) - 0.5) / 64.0; }

vec2 effect(vec2 p, vec2 uv, float t);

void main() {
  px = 0.75 / (u_dpr * u_scale);
  ink_color = u_color;
  vec2 frag = vec2(gl_FragCoord.x, u_res.y - gl_FragCoord.y);
  vec2 uv = frag / u_res;
  vec2 p = rot(u_angle) * ((frag - 0.5 * u_res) / u_dpr) / u_scale;
  vec2 e = clamp(effect(p, uv, u_time), 0.0, 1.0);
  float a = e.x * u_opacity;
  outColor = vec4(mix(ink_color, vec3(1.0), e.y) * a, a);
}
`;
