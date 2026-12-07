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

// Mood panel surfaces for motion-gl.js: the effects.js contract plus an optional `head` (top-level
// GLSL the body calls). State and theme colours arrive in settings.values.
import { WHEEL_C, WHEEL_L, WHEEL_OKLCH_HUES } from '../lib/color-grading.js';

// Mood rose: the open photo graded by the point's mood, with a faint hint of the direction over
// it. Graded image (values[10]) = the engine preview; a plain thumbnail gets a stand-in grade
// (Moody low key, Airy lifted, Dreamy bloom + halation, Crispy punchier). Hints at values[11]
// opacity: Crispy pixel art (effects.js 'mosaic'), Dreamy warm glow, Moody vignetted low key,
// Airy cool high key lit from the top. No photo (u_imageSize 0): light falling off from the point.
// values: [0] x 0..1 (Dreamy..Crispy), [1] y 0..1 (Moody..Airy, as on screen), [2] activity
// 0..1, [3] travel inset from each edge in uv, [4-6] darker and [7-9] lighter theme colour,
// [10] 1 when graded, [11] hint opacity. Point = u_color. Each look parameter mixes a neutral row
// and the four directions with weights W0, W summing to 1 (a corner is half of each).
export const moodRose = {
  id: 'surface-mood-rose',
  section: 'surface',
  head: `
float W0;
vec4 W;
#define MIXW(n, d, c, m, a) (W0 * (n) + W.x * (d) + W.y * (c) + W.z * (m) + W.w * (a))
uniform sampler2D u_image;
uniform vec2 u_imageSize;
// Cover fit of the photo on the pad, and the mip level of one device pixel.
vec2 roseFit;
float roseLod;
const vec3 LUMA = vec3(0.2126, 0.7152, 0.0722);

vec2 roseUV(vec2 c) { return (c * u_dpr / u_res) * roseFit + 0.5; }
vec3 roseSample(vec2 c, float lod) { return textureLod(u_image, roseUV(c), roseLod + lod).rgb; }

// The mood's tone: key, lift, contrast and saturation.
vec3 roseTone(vec3 col) {
  col = pow(clamp(col, 0.0, 1.0), vec3(MIXW(1.0, 0.95, 1.0, 1.45, 0.7)));
  float lift = MIXW(0.0, 0.03, 0.0, 0.0, 0.15);
  col = lift + col * (1.0 - lift);
  col = (col - 0.5) * MIXW(1.0, 0.9, 1.3, 1.1, 0.85) + 0.5;
  return clamp(mix(vec3(dot(col, LUMA)), col, MIXW(1.0, 0.95, 1.2, 0.95, 0.9)), 0.0, 1.0);
}

// Photo colour at c (p space) with the mood's grade: local contrast, glow of the highlights and
// the tone. 'lod' adds mip levels (one level per halving of the detail).
vec3 rosePhoto(vec2 c, float lod) {
  vec2 iuv = roseUV(c);
  vec3 col = textureLod(u_image, iuv, roseLod + lod).rgb;
  vec3 blur = textureLod(u_image, iuv, roseLod + lod + 3.0).rgb;
  col += (col - blur) * MIXW(0.0, -0.15, 0.6, 0.3, -0.1);
  col += blur * smoothstep(0.5, 1.0, dot(blur, LUMA)) * MIXW(0.0, 0.0, 0.0, 0.05, 0.1);
  // Dreamy: screened highlight bloom plus halation (red-orange glow around, not on, the
  // highlight). A cool photo (mean colour = top mip) gets more bloom than halation.
  if (W.x > 0.001) {
    vec3 wide = textureLod(u_image, iuv, roseLod + 4.0).rgb;
    float around = smoothstep(0.5, 0.95, dot(textureLod(u_image, iuv, roseLod + 5.5).rgb, LUMA));
    vec3 mean = textureLod(u_image, vec2(0.5), 16.0).rgb;
    float warm = smoothstep(-0.02, 0.12, mean.r - mean.b);
    vec3 bloom = wide * smoothstep(0.45, 0.95, dot(wide, LUMA)) * mix(0.85, 0.55, warm);
    col = 1.0 - (1.0 - clamp(col, 0.0, 1.0)) * (1.0 - bloom * W.x);
    col += vec3(1.0, 0.35, 0.15) * around * (1.0 - smoothstep(0.55, 0.9, dot(col, LUMA))) * mix(0.25, 0.55, warm) * W.x;
  }
  return roseTone(col);
}

// Without a photo: a light that falls off from the point m, cut into steps.
float roseLight(vec2 c, vec2 m, float act, float t) {
  float reach = MIXW(0.42, 0.6, 0.34, 0.22, 0.62) * min(u_res.x, u_res.y) / u_dpr * (1.0 + 0.04 * act * sin(t * 2.4));
  float ambient = MIXW(0.06, 0.12, 0.04, 0.0, 0.42);
  float steps = MIXW(5.0, 8.0, 4.0, 6.0, 6.0);
  float dc = length(c - m) / reach;
  float level = ambient + (1.0 - ambient) * pow(exp(-dc * dc), MIXW(1.0, 0.8, 1.2, 1.8, 0.7));
  level = mix(level, clamp(floor(level * steps) / (steps - 1.0), 0.0, 1.0), MIXW(1.0, 0.0, 1.0, 0.6, 0.5));
  return clamp((level - 0.5) * MIXW(1.0, 0.85, 1.25, 1.1, 0.8) + 0.5, 0.0, 1.0);
}
`,
  glsl: `
    vec2 v = vec2(dataValue(0), dataValue(1));
    float act = dataValue(2);
    float inset = dataValue(3);
    vec3 dark = vec3(dataValue(4), dataValue(5), dataValue(6));
    vec3 light = vec3(dataValue(7), dataValue(8), dataValue(9));
    float X = v.x * 2.0 - 1.0, Y = 1.0 - v.y * 2.0;
    vec4 raw = vec4(max(-X, 0.0), max(X, 0.0), max(Y, 0.0), max(-Y, 0.0));
    float sum = raw.x + raw.y + raw.z + raw.w;
    W = raw / max(sum, 1.0);
    W0 = max(1.0 - sum, 0.0);

    // The pixels: side in CSS px, half side as a fraction of the cell, edge softness and corner
    // rounding.
    bool photo = u_imageSize.x > 0.0;
    float cell = photo ? MIXW(6.0, 11.0, 3.5, 6.0, 7.0) : MIXW(9.0, 15.0, 4.5, 9.0, 7.0);
    float size = MIXW(0.44, 0.46, 0.42, 0.45, 0.38);
    float soft = max(MIXW(0.6, 2.5, 0.3, 0.6, 0.8), px);
    float corner = MIXW(0.0, 0.6, 0.0, 0.1, 0.2);

    // The point in p space (CSS px around the centre, y down).
    vec2 mk = inset + v * (1.0 - 2.0 * inset);
    vec2 mpx = (mk - 0.5) * u_res / u_dpr;
    vec2 cp = p - mpx;
    float md = length(cp);
    vec2 centre = (floor(p / cell) + 0.5) * cell;
    float r = corner * size * cell;
    float cover = smoothstep(soft, -soft, sdBox(p - centre, vec2(size * cell - r)) - r);
    vec3 col;

    if (photo) {
      float pa = u_res.x / u_res.y, ia = u_imageSize.x / u_imageSize.y;
      roseFit = pa > ia ? vec2(1.0, ia / pa) : vec2(pa / ia, 1.0);
      roseLod = max(log2(u_imageSize.x * roseFit.x / u_res.x), 0.0);
      // Toward Crispy the whole photo turns to pixels, coarser toward the edge: each takes the
      // photo's colour over its own area, in fewer steps, with thin dark gaps near the end.
      // Toward Dreamy it softens a little.
      float pix = smoothstep(0.15, 1.0, W.y);
      float pcell = mix(1.0, 7.0, pix);
      bool pixels = pix > 0.01;
      // Engine preview when graded, stand-in grade otherwise. The hints show character only,
      // not what the edit does.
      bool graded = dataValue(10) > 0.5;
      float soften = graded ? 0.0 : W.x + W.w * 0.3;
      vec3 base = graded ? roseSample(p, 0.0) : rosePhoto(p, soften);
      float dream = smoothstep(0.1, 1.0, W.x);
      vec2 pc = pixels ? (floor(p / pcell) + 0.5) * pcell : p;
      float plod = pixels ? log2(max(pcell * u_dpr, 1.0)) : soften + dream;
      vec3 hint = graded ? roseSample(pc, plod) : rosePhoto(pc, plod);
      if (pixels) {
        hint = mix(hint, floor(hint * 6.0 + 0.5) / 6.0, pix * 0.6);
        float pcover = smoothstep(px, -px, sdBox(p - pc, vec2(mix(0.5, 0.42, pix) * pcell)));
        hint = mix(mix(dark, hint, 0.25), hint, pcover);
      }
      // Toward Dreamy the lights bloom, screened over a soft, warm rosy pastel.
      if (dream > 0.001) {
        vec3 glow = graded ? roseSample(p, 3.5) : rosePhoto(p, 3.5);
        vec3 dreamy = 1.0 - (1.0 - hint) * (1.0 - min(glow * 1.5, 1.0) * smoothstep(0.25, 0.85, dot(glow, LUMA)));
        dreamy = mix(vec3(dot(dreamy, LUMA)), dreamy, 0.5) * 0.72 + vec3(0.3, 0.21, 0.23);
        hint = mix(hint, dreamy, dream);
      }
      // Toward Moody a low key that sinks further at the edges; toward Airy a sharp, clean, cool
      // high key with light coming down from the top.
      float edge = smoothstep(0.25, 0.7, length(p * u_dpr / u_res));
      hint = pow(hint, vec3(1.0 + 0.9 * W.z)) * (1.0 - W.z * (0.35 + 0.55 * edge));
      float sky = 1.0 - smoothstep(-0.5, 0.5, p.y * u_dpr / u_res.y);
      vec3 airy = pow(hint, vec3(0.55)) * vec3(0.88, 0.96, 1.0) + vec3(0.05, 0.08, 0.12);
      hint = mix(hint, mix(airy, vec3(0.96, 0.99, 1.0), sky * 0.5), W.w);
      // The tone hints show at twice the character opacity; Crispy's pixels at it. The photo
      // under it a fifth darker, so the cursor and the edge names read on a bright photo.
      float hinted = dataValue(11) * (1.0 + W.x + W.z + W.w);
      col = mix(base, hint, min(hinted, 1.0)) * 0.8;
    } else {
      float level = roseLight(centre, mpx, act, t);
      col = mix(dark, mix(dark, light, level), cover);
      float reach = MIXW(0.42, 0.6, 0.34, 0.22, 0.62) * min(u_res.x, u_res.y) / u_dpr * 0.8;
      col = mix(col, light, MIXW(0.05, 0.35, 0.0, 0.25, 0.05) * exp(-pow(md / reach, 2.0)) * 0.6);
    }

    // The cursor: a crosshair across the pad with a gap around the ring, the origin, a ring with
    // a dark outline that reads on lit pixels too, and the red point.
    col = mix(col, light, (fill(abs(cp.x), 0.5) + fill(abs(cp.y), 0.5)) * smoothstep(13.0, 16.0, md) * 0.22);
    col = mix(col, light, (fill(abs(p.x), 0.5) * fill(abs(p.y), 4.0) + fill(abs(p.y), 0.5) * fill(abs(p.x), 4.0)) * 0.35);
    float ring = 9.0 + act;
    col = mix(col, dark, fill(abs(md - ring), 2.0) * 0.6);
    col = mix(col, light, fill(abs(md - ring), 0.9));
    col = mix(col, dark, fill(md, 4.6) * 0.7);
    col = mix(col, u_color, fill(md, 3.6));
    ink_color = clamp(col + deband(), 0.0, 1.0);
    return vec2(1.0, 0.0);`,
};

// Mood knobs: KNOBS equal cells on a transparent canvas. Each: input-background well, 1 px border,
// red index, track tinted with the knob's effect and lit from 0 to the value. Signed knobs
// (-200..200) sweep 135 degrees each way from twelve, ticks at 0 and ±100, an outer red ring past
// 100; Recovery (0..200, 100 at twelve) sweeps from the lower left. values: [0-4] value as a
// fraction of scale (-1..1 signed, 0..1 last), [5-9] activity 0..1, [10-12] theme input
// background, [13-15] text colour (a light scheme gets light knobs). Index = u_color.
export const moodKnobs = {
  id: 'surface-mood-knobs',
  section: 'surface',
  head: `
const int KNOBS = 5;
const float SWEEP = 2.3561945;
// Angle from 12 o'clock, clockwise on screen (y down), -PI..PI; clockDir is its inverse.
float knobAngle(vec2 q) { return atan(q.x, -q.y); }
// Coverage of an arc of radius r and half width w from angle a0 to a1 (either order), round ends.
float knobArc(vec2 q, float r, float w, float a0, float a1) {
  float lo = min(a0, a1), hi = max(a0, a1);
  if (hi - lo < 0.001) return 0.0;
  float a = knobAngle(q);
  float band = fill(abs(length(q) - r), w) * step(lo, a) * step(a, hi);
  float ends = max(fill(length(q - clockDir(lo) * r), w), fill(length(q - clockDir(hi) * r), w));
  return max(band, ends);
}
// What knob i does, along its track at t (0 at the left end, 1 at the right): Recovery deep
// shadow compression to open luminous range, Brightness dark to light, Contrast flat grey to
// hard black and white, Color grey to the full spectrum, Presence smooth to a fine grain.
vec3 knobTint(int i, float t) {
  if (i == 0) return mix(vec3(0.28, 0.34, 0.42), vec3(0.92, 0.88, 0.8), t);
  if (i == 1) return vec3(mix(0.06, 0.96, t));
  if (i == 2) return vec3(0.5 + (step(0.5, fract(t * 9.0)) - 0.5) * 0.9 * t);
  if (i == 3) return mix(vec3(0.5), clamp(abs(fract(t + vec3(0.0, 2.0, 1.0) / 3.0) * 6.0 - 3.0) - 1.0, 0.0, 1.0), t);
  return vec3(0.55 + (step(0.5, fract(t * mix(3.0, 48.0, t * t))) - 0.5) * 0.5 * t);
}
`,
  glsl: `
    vec3 base = vec3(dataValue(10), dataValue(11), dataValue(12));
    vec3 ink = vec3(dataValue(13), dataValue(14), dataValue(15));
    vec2 css = uv * u_res / u_dpr;
    float cw = u_res.x / u_dpr / float(KNOBS), H = u_res.y / u_dpr;
    int i = int(clamp(floor(css.x / cw), 0.0, float(KNOBS - 1)));
    vec2 q = css - vec2((float(i) + 0.5) * cw, H * 0.5);
    float R = min(cw, H) * 0.29;
    float v = dataValue(i);
    float act = dataValue(KNOBS + i);
    bool unipolar = i == 0;
    float theta = unipolar ? (v * 2.0 - 1.0) * SWEEP : v * SWEEP;
    float zero = unipolar ? -SWEEP : 0.0;
    float d = length(q);
    vec4 acc = vec4(0.0);

    // The track wears what the knob does, dim, and the stretch from 0 to the value lit; ticks at
    // 0 and ±100 on the signed knobs, ends and middle on the last. Under the pointer the track
    // brightens, as the app's borders do.
    float RT = R * 1.28;
    vec3 tint = knobTint(i, clamp(knobAngle(q) / (2.0 * SWEEP) + 0.5, 0.0, 1.0));
    float lit = knobArc(q, RT, 1.25, zero, theta);
    over(acc, mix(base, tint, 0.35 + 0.15 * act), knobArc(q, RT, 1.25, -SWEEP, SWEEP) * (1.0 - lit));
    over(acc, tint, lit);
    for (int k = -1; k <= 1; k++) {
      float a = float(k) * (unipolar ? SWEEP : SWEEP * 0.5);
      over(acc, mix(base, ink, 0.4), fill(seg(q, clockDir(a) * (RT + 3.0), clockDir(a) * (RT + 6.0)), 0.5));
    }

    // Past 100 the outer ring lights red from 100 to the value; Recovery's 100 is at 12 o'clock.
    if ((unipolar ? v : abs(v)) > 0.5) {
      float a100 = unipolar ? 0.0 : sign(v) * SWEEP * 0.5;
      over(acc, u_color, knobArc(q, R * 1.46, 0.75, a100, theta));
    }

    // The well, its border, and the index from near the centre to the rim. A hint of volume, lit
    // from above: the well takes 6% of the text colour on its lit side (a light scheme shades
    // the lower one instead) and the border follows it.
    float up = clamp(0.5 - q.y / (2.0 * R), 0.0, 1.0);
    float lift = dot(ink - base, vec3(1.0)) > 0.0 ? up : 1.0 - up;
    over(acc, mix(base, ink, 0.06 * lift), fill(d, R));
    over(acc, mix(base, ink, (0.22 + 0.2 * act) * (0.75 + 0.5 * lift)), fill(abs(d - R), 0.5));
    over(acc, u_color, fill(seg(q, clockDir(theta) * R * 0.2, clockDir(theta) * R * 0.86), 0.9));
    ink_color = acc.a > 0.0 ? clamp(acc.rgb / acc.a + deband(), 0.0, 1.0) : vec3(0.0);
    return vec2(acc.a, 0.0);`,
};

// Mood colour wheel, drawn like the grading panel's wheel: input-background disc taking the hue
// toward the edge, full hue on a thin rim, 1 px cross; hues are the grading operator's
// WHEEL_OKLCH_HUES (one per 15 degrees, counter-clockwise from the right). Four zone points:
// three tonal ones filled with their tone, the global one hollow; the active one full size with
// the red dot. values: [0-7] zone points (x, y in -1..1, y up, radius = saturation), [8] active
// zone 0..3, [9] activity 0..1, [10-12] theme input background, [13-15] text colour. Dot = u_color.
const hueStops = WHEEL_OKLCH_HUES.map((hue) => hue.toFixed(1)).join(', ');
export const moodWheel = {
  id: 'surface-mood-wheel',
  section: 'surface',
  head: `
const float WHEEL_HUE[${WHEEL_OKLCH_HUES.length}] = float[${WHEEL_OKLCH_HUES.length}](${hueStops});
// sRGB of an Oklch colour, hue in degrees, clipped to the gamut.
vec3 wheelOklch(float L, float C, float hue) {
  float h = radians(hue);
  float a = C * cos(h), b = C * sin(h);
  float l = L + 0.3963377774 * a + 0.2158037573 * b;
  float m = L - 0.1055613458 * a - 0.0638541728 * b;
  float s = L - 0.0894841775 * a - 1.2914855480 * b;
  l = l * l * l;
  m = m * m * m;
  s = s * s * s;
  vec3 lin = clamp(vec3(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
                        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
                        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s), 0.0, 1.0);
  return mix(12.92 * lin, 1.055 * pow(lin, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, lin));
}
// The wheel's colour at an angle in degrees, counter-clockwise from the right: the Oklch hues
// interpolated the short way round, at the wheel's lightness and chroma.
vec3 wheelHue(float angle) {
  float f = mod(angle, 360.0) / 15.0;
  int i = int(floor(f));
  float h0 = WHEEL_HUE[i], h1 = WHEEL_HUE[min(i + 1, ${WHEEL_OKLCH_HUES.length - 1})];
  float d = mod(h1 - h0 + 540.0, 360.0) - 180.0;
  return wheelOklch(${WHEEL_L.toFixed(3)}, ${WHEEL_C.toFixed(3)}, h0 + d * fract(f));
}
`,
  glsl: `
    vec3 base = vec3(dataValue(10), dataValue(11), dataValue(12));
    vec3 ink = vec3(dataValue(13), dataValue(14), dataValue(15));
    int current = int(dataValue(8) + 0.5);
    float act = dataValue(9);
    float RW = min(u_res.x, u_res.y) / u_dpr * 0.46;
    float d = length(p);
    float angle = degrees(atan(-p.y, p.x));
    vec4 acc = vec4(0.0);

    // Disc and rim, as ColorWheel paints them; a 1 px border outside.
    vec3 hue = wheelHue(angle);
    over(acc, mix(base, hue, 0.28 * clamp(d / RW, 0.0, 1.0)), fill(d, RW));
    over(acc, hue, fill(d, RW) * smoothstep(RW * 0.917 - px, RW * 0.927 + px, d));
    over(acc, mix(base, ink, 0.22 + 0.15 * act), fill(abs(d - RW - 1.0), 0.5));
    // The cross and the centre mark.
    float cross = (fill(abs(p.x), 0.5) + fill(abs(p.y), 0.5)) * fill(d, RW * 0.917);
    over(acc, ink, clamp(cross, 0.0, 1.0) * 0.28);
    over(acc, ink, max(fill(abs(p.x), 0.7) * fill(abs(p.y), 6.0), fill(abs(p.y), 0.7) * fill(abs(p.x), 6.0)) * 0.6);

    // The zones, each point in its own tone, the global one hollow: the active one whole with the
    // red dot, the others small and faint, there to be picked up.
    for (int k = 0; k < 4; k++) {
      float on = k == current ? 1.0 : 0.0;
      float r = mix(3.5, 7.0 + act, on);
      float shown = mix(0.45, 1.0, on);
      float dz = length(p - vec2(dataValue(k * 2), -dataValue(k * 2 + 1)) * RW);
      vec3 tone = k == 3 ? base : mix(base, ink, float(k) * 0.42 + 0.12);
      over(acc, base, fill(dz, r + 1.5) * on);
      over(acc, tone, fill(dz, r - 1.0) * shown);
      over(acc, ink, fill(abs(dz - r), 0.6 + 0.3 * on) * shown);
      over(acc, u_color, fill(dz, 2.6) * on);
    }
    ink_color = acc.a > 0.0 ? acc.rgb / acc.a : vec3(0.0);
    return vec2(acc.a, 0.0);`,
};
