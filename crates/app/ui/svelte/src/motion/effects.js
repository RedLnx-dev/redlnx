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

// Effect catalogue. `glsl` is the body of `vec2 effect(vec2 p, vec2 uv, float t)` (see glsl.js);
// `defaults` override the shared settings in motion-gl.js.
import { MAX_AXES } from './glsl.js';

const fx =(id, name, family, defaults, glsl) => ({ id, name, family, defaults, glsl });

// Transfer scene in rem measures scaled to the canvas. A variant sets hiX/hiAmt (where the bits
// light up) after the setup, paints its sheets between back and front, and ends with XFER_END.
const XFER_SETUP = `
    float Wc = u_res.x / u_dpr / u_scale, Hc = u_res.y / u_dpr / u_scale;
    float rem = min(Wc / 21.0, Hc / 7.5);
    float T = t / 0.578;                 // seconds at the default speed, as in the CSS scene
    float ph = fract(T / 2.6);
    vec3 cBorder = vec3(0.302), cBody = vec3(0.071, 0.071, 0.082), cElev = vec3(0.086, 0.086, 0.098), cMuted = vec3(0.502, 0.502, 0.522);
    vec3 red = u_color;
    float SW = 19.0 * rem, SH = 6.6 * rem, FW = 4.4 * rem, FH = 3.1 * rem;
    vec2 cs = vec2(-SW * 0.5 + FW * 0.5, SH * 0.5 - FH * 0.5);
    vec2 ct = vec2(SW * 0.5 - FW * 0.5, cs.y);
    float lw = max(0.5, rem / 32.0);
    float rad = rem * 0.25;
    float travel = SW - FW;
    vec2 rest = vec2(-SW * 0.5 + FW * 0.3 + 0.75 * rem, SH * 0.5 - FH * 0.25 - 0.925 * rem);
    float chX0 = -SW * 0.5 + FW, chX1 = SW * 0.5 - FW;
    float send = ph < 0.2 ? smoothstep(0.0, 0.2, ph) : 1.0 - smoothstep(0.2, 1.0, ph);
    float receive = ph < 0.7 ? 0.0 : (ph < 0.85 ? smoothstep(0.7, 0.85, ph) : 1.0 - smoothstep(0.85, 1.0, ph));
    vec4 acc = vec4(0.0);
    float hot = 0.0;
    float hiX = 0.0, hiAmt = 0.0;`;

const XFER_BACK = `
    {
      // Source folder: the lip reaches into the body so the two draw as one
      // outline, with no line where they meet; the whole folder squeezes when it sends.
      vec2 q = (p - cs) / (1.0 - 0.06 * send);
      float lip = sdRBox(q - vec2(-FW * 0.275, -FH * 0.5 - 0.125 * rem), vec2(FW * 0.225, 0.375 * rem), vec4(0.0, rad, 0.0, rad));
      float body = sdRBox(q, vec2(FW, FH) * 0.5, vec4(rad, rad, rad, 0.0));
      float back = min(lip, body);
      over(acc, cBody, fill(back, 0.0));
      over(acc, cBorder, fill(abs(back), lw));
    }
    {
      // Three rows of scrolling bits, faded at both ends; they light up around hiX.
      float chW = chX1 - chX0;
      float mask = smoothstep(chX0, chX0 + chW * 0.18, p.x) * smoothstep(chX1, chX1 - chW * 0.18, p.x);
      float charW = rem * 0.375;
      float gy = rem * 0.0875;
      for (int r = 0; r < 3; r++) {
        float fr = float(r);
        float x = p.x - chX0 - (T + fr * 0.9) * 40.0 * charW / (4.0 + fr * 1.5);
        float ci = floor(x / charW);
        vec2 lc = vec2(floor(fract(x / charW) * 4.0), floor((p.y - (fr - 1.0) * rem) / gy + 2.5));
        float g = glyph(int(step(0.5, hash(vec2(mod(ci, 40.0), fr)))), lc) * mask;
        float lit = hiAmt * exp(-pow((p.x - hiX) / (1.8 * rem), 2.0));
        over(acc, mix(cMuted, red, lit), g * (0.45 + 0.55 * lit));
        hot = max(hot, g * lit * 0.4);
      }
    }
    {
      // Destination folder, tinted with the accent; lip and body as one outline.
      vec2 q = p - ct;
      float lip = sdRBox(q - vec2(-FW * 0.275, -FH * 0.5 - 0.125 * rem), vec2(FW * 0.225, 0.375 * rem), vec4(0.0, rad, 0.0, rad));
      float body = sdRBox(q, vec2(FW, FH) * 0.5, vec4(rad, rad, rad, 0.0));
      float back = min(lip, body);
      over(acc, red, fill(back, 0.0) * 0.1);
      over(acc, red, fill(abs(back), lw) * 0.4);
    }`;

// Paints one sheet: centre sp, rotation sr (degrees, clockwise), scale ss, opacity so.
const XFER_SHEET = (sp, sr, ss, so, extra = '') => `
    {
      vec2 q = rot(radians(${sr})) * (p - ${sp}) / ${ss};
      vec2 hb = vec2(0.75, 0.925) * rem;
      float d = sdRBox(q, hb, vec4(rem * 0.125));
      float shadow = sdRBox(rot(radians(${sr})) * (p - ${sp} - vec2(0.0, 0.35 * rem)) / ${ss}, hb, vec4(rem * 0.125));
      over(acc, vec3(0.0), smoothstep(rem * 0.6, -rem * 0.2, shadow) * 0.35 * ${so});
      over(acc, cElev, fill(d, 0.0) * ${so});
      ${extra}
      float corner = step(dot(q - vec2(hb.x, -hb.y), vec2(-0.7071, 0.7071)), 0.4 * rem);
      over(acc, red, fill(d, 0.0) * corner * ${so});
      over(acc, red, fill(abs(d), lw) * ${so});
    }`;

const XFER_FRONT = `
    {
      // The open front of the destination: it skews further and lifts while receiving.
      vec2 o = vec2(ct.x - FW * 0.5 + 0.15 * rem, ct.y + FH * 0.5 - 0.15 * rem * receive);
      float k = tan(radians(-6.0 - 8.0 * receive));
      vec2 d0 = p - o;
      vec2 l = vec2(d0.x - k * d0.y, d0.y);
      float fw = FW - 0.15 * rem, fh = FH * 0.82;
      float flap = sdRBox(l - vec2(fw * 0.5, -fh * 0.5), vec2(fw, fh) * 0.5, vec4(rad));
      over(acc, red, exp(-max(flap, 0.0) / (rem * 0.5)) * receive * u_glow);
      over(acc, cElev, fill(flap, 0.0));
      over(acc, red, fill(abs(flap), lw) * (0.4 + 0.6 * receive));
      hot = max(hot, fill(abs(flap), lw) * receive * 0.3);
    }`;

const XFER_END = `
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`;

// Keyframes of .sheet in the CSS: translate (fraction of the travel, rem), rotate, scale at
// 0/30/60/90/100%, ease-out per segment; opacity 0 -> 1 by 12%, back to 0 from 90%.
const XFER_KEYS = (s) => `
      vec4 ka, kb; float kf;
      if (${s} < 0.3) { ka = vec4(0.0, 0.0, -4.0, 0.8); kb = vec4(0.25, -2.4, -10.0, 1.0); kf = ${s} / 0.3; }
      else if (${s} < 0.6) { ka = vec4(0.25, -2.4, -10.0, 1.0); kb = vec4(0.7, -2.6, 8.0, 1.0); kf = (${s} - 0.3) / 0.3; }
      else if (${s} < 0.9) { ka = vec4(0.7, -2.6, 8.0, 1.0); kb = vec4(1.0, 0.0, 2.0, 0.9); kf = (${s} - 0.6) / 0.3; }
      else { ka = vec4(1.0, 0.0, 2.0, 0.9); kb = vec4(1.0, 0.4, 0.0, 0.85); kf = (${s} - 0.9) / 0.1; }
      vec4 key = mix(ka, kb, 1.0 - (1.0 - kf) * (1.0 - kf));
      float kop = ${s} < 0.12 ? smoothstep(0.0, 0.12, ${s}) : (${s} < 0.9 ? 1.0 : 1.0 - smoothstep(0.9, 1.0, ${s}));
      vec2 kpos = rest + vec2(key.x * travel, key.y * rem);`;

// LiberationIcon 'hero-clock' (48 units): rim r 19, quarter ticks 13..16, minute hand 10 up, hour
// hand 8.06 towards four, red pivot ring r 1.5, stroke 0.55 at size 1.6. 'u' = one icon unit,
// T = seconds at the default speed, 'ang' = clockwise angle from twelve.
const DIAL_SETUP = `
    float R = min(u_res.x, u_res.y) / u_dpr / u_scale * 0.46;
    float u = R / 19.0;
    float hw = 0.275 * u * u_radius / 1.6;
    float T = t / 0.578, TAU = 6.2831853;
    float rr = length(p);
    float ang = mod(atan(p.x, -p.y), TAU);
    vec3 cMuted = vec3(0.502, 0.502, 0.522), cBright = vec3(0.94);
    vec4 acc = vec4(0.0);
    float hot = 0.0;
    vec2 qa = abs(p);
    float ticks = min(seg(qa, vec2(0.0, 13.0 * u), vec2(0.0, 16.0 * u)), seg(qa, vec2(13.0 * u, 0.0), vec2(16.0 * u, 0.0)));`;
const DIAL_FACE = (alpha) => `
    over(acc, cMuted, max(fill(abs(rr - 19.0 * u), hw), fill(ticks, hw)) * ${alpha});`;
const DIAL_HAND = (a, len) => `seg(p, vec2(0.0), clockDir(${a}) * ${len} * u)`;
const DIAL_PIVOT = `
    over(acc, u_color, fill(abs(rr - 1.5 * u), hw));`;

// LiberationPrivacy zero cards: slashed mono zero, and a 240 x 40 signal strip stretched to the
// box (preserveAspectRatio none) with a dotted guide (dash 1, gap 7), red core r 2 and an
// outgoing ring. 'q' in strip units, sx/sy = px per unit.
const ZERO_STRIP = `
    float Wc = u_res.x / u_dpr / u_scale, Hc = u_res.y / u_dpr / u_scale;
    float sx = Wc * 0.94 / 240.0, sy = min(Hc * 0.9, Wc * 0.94 * 0.16) / 40.0, su = sqrt(sx * sy);
    float T = t / 0.578;
    float lw = 0.6 * su * u_radius / 1.2;
    vec4 acc = vec4(0.0);
    float hot = 0.0;
    vec2 q = vec2(p.x / sx + 120.0, p.y / sy + 20.0);
    float guide = fill(length(vec2((mod(q.x + 3.5, 8.0) - 4.0) * sx, p.y)), lw) * step(abs(p.x), 120.0 * sx);
    over(acc, vec3(0.4), guide * 0.55);
    float rc = 2.0 * su;`;
// Amplitude of the inbound packets of Absorb at x px: zero near the core and at the ends.
const ZERO_ENVELOPE = (x) => `(amp * smoothstep(0.06, 0.4, abs(${x}) / halfW) * smoothstep(1.0, 0.86, abs(${x}) / halfW)
      * pow(0.5 + 0.5 * cos(6.2832 * (abs(${x}) / halfW * 2.0 + T * 0.4)), 3.0))`;
// Odometer drum position in digits at cycle time ph: one full turn (ten digits) in 2.4 s, a gentle
// start and a long spin-down, with a last small give past zero; then it rests on zero.
const ODO_V = (ph) => `(10.0 * (1.0 - pow(1.0 - smoothstep(0.0, 2.4, ${ph}), 2.0))
      + 0.06 * sin(3.1416 * clamp((${ph} - 2.04) / 0.36, 0.0, 1.0)))`;
// Distance to a trace y = f(x) in px (f maps a GLSL x expression to GLSL), slope by finite difference.
const ZERO_TRACE = (f) => `
    float traceY = ${f('p.x')}, traceS = (${f('(p.x + 0.5)')} - traceY) * 2.0;
    float traceD = abs(p.y - traceY) / sqrt(1.0 + traceS * traceS);`;
// The slashed zero sized to the box: centre line half size (w, h), stroke half width sw.
const ZERO_GLYPH = `
    float Wc = u_res.x / u_dpr / u_scale, Hc = u_res.y / u_dpr / u_scale;
    float h = min(Hc * 0.36, Wc * 0.36 * 1.64), w = h / 1.64, sw = 0.2 * w * u_radius / 1.6;
    float T = t / 0.578;
    vec3 cMuted = vec3(0.502, 0.502, 0.522), cBright = vec3(0.94);
    vec4 acc = vec4(0.0);
    float hot = 0.0;`;

const catalogue = [
  fx('ember', 'Ember matrix', 'DOT MATRIX', {}, `
    vec2 id; vec2 q = cellOf(p, u_cell, id);
    float h = hash(id);
    float r = min(u_radius * (0.8 + 0.5 * h * u_chaos), u_cell * 0.42);
    float d = length(q);
    float light = blobs(uv, t);
    float flick = 1.0 - u_chaos * 0.5 * (0.5 + 0.5 * sin(t * 5.0 + h * 40.0));
    float spark = step(0.9, h) * light * (0.5 + 0.5 * sin(t * 6.0 + h * 30.0));
    float ink = (fill(d, r) + halo(d, r, u_cell * 0.5)) * (0.1 + 0.9 * light) * flick;
    return vec2(ink + spark * fill(d, r * 1.2) * 0.4, spark * 0.25);`),

  fx('bayer', 'Bayer bloom', 'ORDERED DITHER', { size: 2.1, density: 65, glow: 9, chaos: 30 }, `
    float c = u_cell * 0.5;
    vec2 id; vec2 q = cellOf(p, c, id);
    float v = blobs(uv, t * 1.2) * 0.9 + 0.25 * u_chaos * (noise(id * 0.12 + t) - 0.5) + 0.08;
    float s = c * 0.42 * clamp(u_radius / 2.0, 0.35, 1.2);
    return vec2(step(bayer(id), v) * fill(max(abs(q.x), abs(q.y)), s), 0.0);`),

  fx('halftone', 'Paper waves', 'HALFTONE', { density: 45, size: 2.4, glow: 0, color: '#e7dfce', opacity: 70 }, `
    vec2 id; vec2 q = cellOf(rot(0.5236) * p, u_cell, id);
    vec2 c = (id + 0.5) * u_cell;
    float w = 0.5 + 0.5 * sin(c.x * 0.014 + c.y * 0.009 - t * 1.8);
    w = mix(w, fbm(c * 0.004 + t * 0.25), u_chaos * 0.6);
    return vec2(fill(length(q), u_cell * 0.5 * w * clamp(u_radius / 2.3, 0.3, 1.4)), 0.0);`),

  fx('scan', 'Signal sweep', 'SCANLINES', { density: 73, size: 0.8, glow: 32, chaos: 14 }, `
    float pitch = u_cell * 0.45;
    float row = floor(p.y / pitch);
    float line = fill(abs((fract(p.y / pitch) - 0.5) * pitch), u_radius * 0.4);
    float dy = uv.y - (fract(t * 0.3) * 1.3 - 0.15);
    float band = exp(-dy * dy * 90.0) + 0.5 * exp(dy * 7.0) * step(dy, 0.0);
    float jitter = 1.0 + u_chaos * (hash(vec2(row, floor(t * 12.0))) - 0.5);
    return vec2(line * (0.08 + band * jitter), band * 0.35 * line);`),

  fx('moire', 'Interference', 'MOIRÉ', { density: 60, glow: 4, chaos: 32, opacity: 70 }, `
    vec2 off = vec2(sin(t * 0.37), cos(t * 0.29)) * 60.0;
    vec2 a = rot(t * 0.12) * p - vec2(90.0, 0.0);
    vec2 b = rot(-t * 0.09) * p + vec2(90.0, 0.0) + off;
    float k = 6.2832 / u_cell;
    float m = (0.5 + 0.5 * sin(length(a) * k)) * (0.5 + 0.5 * sin(length(b) * k));
    return vec2(smoothstep(0.55 - u_chaos * 0.25, 0.95, m), 0.0);`),

  fx('orbit', 'Orbital pulse', 'RADIAL FIELD', { density: 65, size: 1.6, glow: 30, chaos: 20 }, `
    vec2 id; vec2 q = cellOf(p, u_cell, id);
    float d = length(q);
    float dist = length((id + 0.5) * u_cell);
    float maxR = length(u_res) / u_dpr * 0.6 / u_scale;
    float wave = 0.0;
    for (int i = 0; i < 3; i++) {
      float ph = fract(t * 0.22 + float(i) / 3.0);
      float x = (dist - ph * maxR) / (18.0 + u_chaos * 50.0);
      wave += exp(-x * x) * (1.0 - ph);
    }
    return vec2((fill(d, u_radius) + halo(d, u_radius, u_cell * 0.5)) * (0.07 + wave), wave * 0.2);`),

  fx('rain', 'Data rain', 'SIGNAL STREAM', { density: 44, size: 1.1, glow: 28, chaos: 73, opacity: 80 }, `
    float colW = u_cell * 0.8;
    float cx = floor(p.x / colW);
    float h = hash(vec2(cx, 7.0));
    float seg = u_cell * (2.0 + h * 5.0);
    float yy = p.y - t * (0.6 + h * 1.2) * (90.0 + u_chaos * 140.0) + h * 997.0;
    float fy = fract(yy / seg);
    float on = step(0.35 * (1.0 - u_chaos * 0.5), hash(vec2(cx, floor(yy / seg))));
    float xw = abs(fract(p.x / colW) - 0.5) * colW;
    float line = fill(xw, u_radius * 0.5) + halo(xw, u_radius * 0.5, colW * 0.5) * 0.5;
    return vec2(line * pow(fy, 2.5) * on, step(0.96, fy) * on);`),

  fx('grain', 'Silver grain', 'FILM NOISE', { density: 82, size: 0.8, glow: 0, chaos: 90, color: '#e7dfce', opacity: 55 }, `
    float frame = floor(t * 14.0);
    vec2 g = floor(p / max(u_radius * 1.2, 1.0));
    float n = hash(g + frame * vec2(17.13, 9.71));
    float clump = fbm(p * 0.008 + vec2(t * 0.4, -t * 0.2));
    float thr = 1.0 - (0.18 + u_density * 0.35) * (0.5 + u_chaos * clump * 1.4);
    return vec2(step(thr, n) * (0.35 + 0.65 * hash(g * 1.31 + frame)), 0.0);`),

  fx('cross', 'Focus field', 'CROSS GRID', { density: 34, size: 1.4, glow: 13, chaos: 25, color: '#91b5ae', opacity: 80 }, `
    vec2 id; vec2 q = cellOf(p, u_cell, id);
    q = rot((noise(id * 0.15 + t * 0.5) - 0.5) * u_chaos * 3.1416) * q;
    float a = u_radius * 2.2, w = u_radius * 0.35;
    float cr = max(fill(abs(q.x), w) * fill(abs(q.y), a), fill(abs(q.y), w) * fill(abs(q.x), a));
    return vec2(cr * (0.12 + 0.88 * blobs(uv, t)), 0.0);`),

  fx('contour', 'Contour drift', 'TOPOGRAPHY', { density: 45, size: 0.9, glow: 5, chaos: 54, opacity: 75 }, `
    vec2 q = p * (0.12 / u_cell);
    float h = fbm(q + vec2(t * 0.12, t * 0.05)) + u_chaos * 0.35 * fbm(q * 2.7 - t * 0.15);
    float v = h * 12.0 - t * 0.6;
    float g = abs(fract(v - 0.5) - 0.5) / max(fwidth(v), 1e-4);
    float w = u_radius * 0.6 * u_dpr * u_scale;
    return vec2((1.0 - smoothstep(w, w + 1.0, g)) * (0.35 + 0.65 * blobs(uv, t * 0.7)), 0.0);`),

  fx('bracket', 'Corner marks', 'CORNER BRACKETS', { density: 40, size: 1.5, glow: 18, chaos: 40 }, `
    vec2 id; vec2 q = cellOf(p, u_cell, id);
    float h = hash(id);
    float slot = floor(t * 0.9 + h * 7.0);
    float on = step(u_chaos * 0.6, hash(id + slot * 3.1));
    float full = step(0.9, hash(id * 1.7 + slot));
    float c = u_cell * 0.36 * (1.0 + 0.18 * sin(t * 2.5 + h * 6.2832));
    float a = u_radius * 2.4, w = u_radius * 0.22;
    vec2 A = vec2(-c), B = vec2(c), T = vec2(c, -c), L = vec2(-c, c);
    float d = min(min(seg(q, A, A + vec2(a, 0.0)), seg(q, A, A + vec2(0.0, a))), min(seg(q, B, B - vec2(a, 0.0)), seg(q, B, B - vec2(0.0, a))));
    float d2 = min(min(seg(q, T, T - vec2(a, 0.0)), seg(q, T, T + vec2(0.0, a))), min(seg(q, L, L + vec2(a, 0.0)), seg(q, L, L - vec2(0.0, a))));
    float ink = fill(d, w) * max(on, full) + (fill(d2, w) + fill(length(q), u_radius * 0.5)) * full;
    float light = blobs(uv, t);
    return vec2(ink * (0.15 + 0.85 * light), full * light * 0.5);`),

  fx('xtrans', 'Sensor mosaic', 'X-TRANS CFA', { density: 62, size: 2.6, glow: 12, chaos: 35, opacity: 80 }, `
    float pitch = u_cell * 0.75;
    vec2 id; vec2 q = cellOf(p, pitch, id);
    int ch = CFA[int(mod(id.y, 6.0)) * 6 + int(mod(id.x, 6.0))];
    float lvl = ch == 0 ? 0.72 : (ch == 1 ? 1.0 : 0.3);
    float wave = 0.5 + 0.5 * sin((id.x + id.y) * 0.22 - t * 2.4);
    float flick = 1.0 - u_chaos * 0.5 * hash(id + floor(t * 6.0));
    float light = mix(blobs(uv, t), wave, 0.55);
    return vec2(fill(max(abs(q.x), abs(q.y)), min(pitch * 0.45, u_radius * 1.3)) * lvl * (0.12 + 0.88 * light) * flick, 0.0);`),

  fx('histogram', 'Luma scrub', 'HISTOGRAM', { density: 58, size: 1.6, glow: 26, chaos: 38 }, `
    float pitch = max(2.5, u_cell * 0.32);
    float bx = floor(p.x / pitch);
    float fx = fract(p.x / pitch) * pitch;
    float x = (bx + 0.5) * pitch;
    float H = 0.0;
    for (int i = 0; i < 4; i++) {
      float fi = float(i);
      float c = (hash1(fi) * 2.0 - 1.0) * 320.0 + sin(t * (0.5 + 0.2 * fi) + fi * 2.0) * 120.0;
      float w = 25.0 + hash1(fi + 9.0) * 90.0 * (0.7 + 0.3 * sin(t * 0.8 + fi));
      float dx = (x - c) / w;
      H += (0.35 + 0.65 * hash1(fi + 3.0)) * exp(-dx * dx);
    }
    H *= 1.0 + u_chaos * (noise(vec2(bx * 0.7, t * 3.0)) - 0.5);
    H = clamp(H, 0.0, 1.3) / 1.3;
    float bar = fill(abs(fx - pitch * 0.4), min(pitch * 0.4, u_radius * 0.7)) * step(1.0 - H * 0.75 - 0.01, uv.y);
    float scrub = exp(-pow((uv.x - (fract(t * 0.18) * 1.2 - 0.1)) * 9.0, 2.0));
    return vec2(bar * (0.3 + 0.5 * H + 0.5 * scrub), scrub * 0.4 * bar);`),

  fx('parade', 'Parade', 'RGB SCOPES', { density: 55, size: 1.4, glow: 22, chaos: 55 }, `
    float col = floor(uv.x * 3.0);
    float lx = fract(uv.x * 3.0);
    float center = 0.58 + 0.2 * sin(lx * 6.2832 + col * 2.0 + t * 1.1) + 0.06 * sin(lx * 18.85 - t * 2.3);
    float dens = exp(-pow((uv.y - center) / (0.1 * (0.4 + u_chaos)), 2.0));
    float n = hash(floor(p / max(u_radius * 1.2, 1.5)) + floor(t * 12.0) * 1.7);
    float pulse = 0.55 + 0.45 * sin(t * 1.8 + col * 2.1);
    float gap = smoothstep(0.0, 0.03, lx) * smoothstep(1.0, 0.97, lx);
    return vec2(step(1.0 - dens * 0.85, n) * pulse * gap, 0.0);`),

  fx('fader', 'Fader rack', 'SLIDER TRACKS', { density: 42, size: 1.3, glow: 10, chaos: 45, color: '#e7dfce', opacity: 80 }, `
    float pitch = u_cell * 1.1;
    float W = 420.0;
    float row = floor(p.y / pitch);
    float fy = (fract(p.y / pitch) - 0.5) * pitch;
    float h = hash(vec2(row, 3.0));
    float x = mod(p.x + h * W, W) - W * 0.5;
    float tx = sin(t * (0.6 + h * 0.9) * (1.0 + u_chaos) + h * 6.2832) * W * 0.4;
    float track = fill(abs(fy), u_radius * 0.18) * 0.3;
    float run = fill(abs(fy), u_radius * 0.35) * step(min(0.0, tx), x) * step(x, max(0.0, tx)) * 0.85;
    float thumb = fill(abs(sdBox(vec2(x - tx, fy), vec2(u_radius * 0.9, u_radius * 2.4))), u_radius * 0.2);
    return vec2(max(max(track, run), thumb), thumb * 0.3);`),

  fx('sprocket', 'Filmstrip', 'PERFORATION', { density: 46, size: 1.2, glow: 8, chaos: 30, opacity: 75 }, `
    float stripH = u_cell * 7.0;
    float period = stripH + u_cell * 1.6;
    float y = mod(p.y, period);
    float dir = mod(floor(p.y / period), 2.0) < 1.0 ? 1.0 : -1.0;
    float pitch = u_cell * 1.15;
    float x = p.x + dir * t * 70.0 * (1.0 + u_chaos);
    float fx = mod(x, pitch) - pitch * 0.5;
    float hy = u_cell * 0.55 + pitch * 0.33;
    vec2 hole = vec2(pitch * 0.24, pitch * 0.33);
    float holes = max(fill(sdBox(vec2(fx, y - hy), hole), 0.0), fill(sdBox(vec2(fx, y - stripH + hy), hole), 0.0));
    float box = sdBox(vec2(mod(x, pitch * 6.0) - pitch * 3.0, y - stripH * 0.5), vec2(pitch * 2.8, stripH * 0.5 - u_cell * 1.6));
    float frame = fill(abs(box), u_radius * 0.2) * 0.6 + step(box, 0.0) * 0.08;
    float edges = (fill(abs(y - u_radius * 0.3), u_radius * 0.25) + fill(abs(y - stripH + u_radius * 0.3), u_radius * 0.25)) * 0.5;
    return vec2((holes + frame + edges) * step(y, stripH), 0.0);`),

  fx('star', 'Liberation', 'STAR FIELD', { density: 44, size: 1.5, glow: 30, chaos: 55 }, `
    vec2 id; vec2 q = cellOf(p + vec2(t * 22.0, t * 9.0), u_cell, id);
    float h = hash(id);
    float show = step(h, 0.3 + u_chaos * 0.35);
    float bright = step(0.9, hash(id + 3.0));
    float r = min(u_radius * 1.6 * (0.6 + 0.6 * hash(id + 7.0)) * (1.0 + bright * 0.7), u_cell * 0.4);
    // Jitter only as far as the star still fits inside its cell, so no tip is cut.
    vec2 off = (hash2(id + 5.0) - 0.5) * 2.0 * max(u_cell * 0.5 - r * 1.15, 0.0) * u_chaos;
    float d = sdStar5(vec2(q.x - off.x, off.y - q.y), r, 0.42);
    float edge = u_cell * 0.5 - max(abs(off.x), abs(off.y));
    float tw = 0.35 + 0.65 * (0.5 + 0.5 * sin(t * (2.0 + h * 4.0) + h * 40.0));
    return vec2((fill(d, 0.0) + halo(d + r, r, edge) * 0.6) * tw * show, bright * tw * show * 0.4);`),

  fx('zebra', 'Zebra', 'CLIPPING', { density: 50, size: 1.6, glow: 6, chaos: 30, color: '#e7dfce', opacity: 70 }, `
    float pitch = u_cell * 0.6;
    vec2 q = rot(0.7854) * p;
    float stripe = fill(abs(mod(q.y + t * 45.0, pitch) - pitch * 0.5), min(pitch * 0.45, u_radius * 0.6));
    float hl = blobs(uv, t * 0.9) + u_chaos * 0.3 * (fbm(p * 0.006 + t * 0.3) - 0.5);
    return vec2(stripe * (0.05 + 0.95 * smoothstep(0.4, 0.55, hl)), 0.0);`),

  fx('subpixel', 'Subpixel', 'LCD STRIPE', { density: 60, size: 2, glow: 20, chaos: 25 }, `
    float cell = u_cell * 0.9;
    vec2 id; vec2 q = cellOf(p, cell, id);
    float k = clamp(floor((q.x / cell + 0.5) * 3.0), 0.0, 2.0);
    float cx = ((k + 0.5) / 3.0 - 0.5) * cell;
    float bar = fill(abs(q.x - cx), cell / 3.0 * 0.35 * min(1.0, u_radius / 2.0)) * fill(abs(q.y), cell * 0.42);
    float lvl = k < 0.5 ? 1.0 : (k < 1.5 ? 0.6 : 0.3);
    float img = smoothstep(0.25, 0.75, fbm(id * 0.06 + vec2(t * 0.35 + k * 1.7, t * 0.1)) + u_chaos * 0.3 * (hash(id + floor(t * 8.0)) - 0.5));
    float band = 0.35 + 0.65 * exp(-pow((uv.y - fract(t * 0.35)) * 5.0, 2.0));
    return vec2(bar * lvl * img * band, 0.0);`),

  fx('bokeh', 'Bokeh', 'APERTURE', { density: 45, size: 2.2, glow: 40, chaos: 60, opacity: 75, color: '#ed8a51' }, `
    // Three depth layers of soft rounded-hexagon discs; neighbours are scanned so discs can cross cells.
    float ink = 0.0;
    for (int layer = 0; layer < 3; layer++) {
      float fl = float(layer);
      float cb = 110.0 + fl * 60.0;
      vec2 pp = p + vec2(sin(t * 0.2 + fl * 2.0) * 30.0, t * (8.0 + fl * 6.0));
      vec2 ip = floor(pp / cb);
      for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
        vec2 id = ip + vec2(float(x), float(y));
        vec2 key = id + fl * 31.0;
        float h = hash(key);
        if (h > 0.2 + 0.55 * u_density) continue;
        float r = cb * (0.18 + 0.32 * hash(key + 2.0)) * u_radius / 2.2 * (1.0 + 0.08 * sin(t * 0.8 + h * 20.0));
        vec2 v = rot(h * 6.2832) * (pp - (id + 0.5 + (hash2(key + 9.0) - 0.5) * u_chaos) * cb);
        float d = mix(length(v), sdHex(v, r) + r, 0.6) - r;
        float soft = r * (0.06 + 0.1 * fl) + px;
        float disc = smoothstep(soft, -soft, d);
        float rim = smoothstep(-soft * 4.0, -soft, d) * disc;
        float a = disc * (0.08 + 0.12 * hash(key + 4.0)) + rim * 0.08 * (0.5 + u_glow);
        ink = 1.0 - (1.0 - ink) * (1.0 - a * (0.6 + 0.2 * fl));
      }
    }
    return vec2(ink * 1.6, 0.0);`),

  fx('stage', 'Stage light', 'BEAMS', { density: 62, size: 1.6, glow: 35, chaos: 35 }, `
    vec2 id; vec2 q = cellOf(p, u_cell, id);
    float d = length(q);
    vec2 a = vec2(aspect(), 1.0);
    float light = 0.0;
    for (int i = 0; i < 4; i++) {
      float fi = float(i);
      float ang = sin(t * (0.7 + 0.17 * fi) + fi * 1.7) * (0.35 + u_chaos * 0.3);
      vec2 dir = vec2(sin(ang), cos(ang));
      vec2 v = uv * a - vec2((fi + 0.5) / 4.0 * a.x, -0.08);
      float along = dot(v, dir);
      float wdt = along * (0.1 + u_chaos * 0.08);
      light += step(0.0, along) * smoothstep(wdt, wdt * 0.2, abs(dot(v, vec2(dir.y, -dir.x)))) * (1.0 - clamp(along * 0.5, 0.0, 0.7));
    }
    light = clamp(light, 0.0, 1.0);
    return vec2((fill(d, u_radius) + halo(d, u_radius, u_cell * 0.5)) * (0.05 + light), light * 0.25);`),

  fx('vectorscope', 'Vectorscope', 'RGB SCOPES', { density: 55, size: 1.4, glow: 25, chaos: 45, color: '#91b5ae' }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.42;
    float w = max(u_radius * 0.15, 0.6);
    float rr = length(p);
    float grid = 0.0;
    for (int i = 1; i <= 3; i++) grid = max(grid, fill(abs(rr - R0 * float(i) / 3.0), w));
    grid = max(grid, max(fill(abs(p.x), w) * step(abs(p.y), R0), fill(abs(p.y), w) * step(abs(p.x), R0)));
    grid = max(grid, fill(seg(p, vec2(0.0), vec2(cos(2.1468), -sin(2.1468)) * R0), w));
    const float TARGETS[6] = float[6](103.0, 61.0, 347.0, 283.0, 241.0, 167.0);
    for (int i = 0; i < 6; i++) {
      float a = radians(TARGETS[i]);
      grid = max(grid, fill(abs(sdBox(p - vec2(cos(a), -sin(a)) * R0 * 0.75, vec2(R0 * 0.05))), w));
    }
    float ang = degrees(atan(-p.y, p.x));
    float dA = mod(ang - 123.0 - sin(t * 0.7) * 40.0 * (0.5 + u_chaos) + 540.0, 360.0) - 180.0;
    float cloud = exp(-pow(dA / (18.0 + u_chaos * 45.0), 2.0)) * exp(-pow((rr / R0 - 0.3 - 0.12 * sin(t * 1.3)) / 0.2, 2.0));
    float dots = step(1.0 - cloud * 0.9, hash(floor(p / max(u_radius, 1.0)) + floor(t * 15.0)));
    float trail = exp(-fract(ang / 360.0 + t * 0.2) * 7.0) * step(rr, R0 * 1.05);
    return vec2(grid * (0.3 + 0.7 * trail) + dots, trail * 0.15);`),

  fx('hexdump', 'RAF dump', 'RAW BYTES', { density: 50, size: 2, glow: 15, chaos: 40, opacity: 85 }, `
    float gp = max(1.0, u_cell * 0.1 * u_radius / 2.0);
    vec2 g = floor(p / gp);
    vec2 b = vec2(floor(g.x / 11.0), floor(g.y / 8.0));
    vec2 lc = vec2(mod(g.x, 11.0), mod(g.y, 8.0));
    float v = floor(hash(b + floor(t * (0.5 + hash(b) * 4.0 * u_chaos) + hash(b + 3.0) * 10.0)) * 255.99);
    float on = lc.x < 4.0 ? glyph(int(v / 16.0), lc) : glyph(int(mod(v, 16.0)), lc - vec2(4.0, 0.0));
    float band = exp(-pow((uv.y - (fract(t * 0.25) * 1.2 - 0.1)) * 7.0, 2.0));
    float hot = step(0.92, hash(b + floor(t * 3.0)));
    return vec2(on * (0.35 + 0.65 * max(band, hot)), on * hot * 0.6);`),

  fx('glitch', 'Glitch', 'DATAMOSH', { density: 55, size: 1.8, glow: 10, chaos: 55 }, `
    float slice = floor(uv.y * (12.0 + u_chaos * 30.0));
    float tt = floor(t * 6.0);
    float hit = step(0.75 - u_chaos * 0.3, hash(vec2(slice, tt)));
    vec2 id; vec2 q = cellOf(p + vec2((hash(vec2(slice, tt + 1.0)) - 0.5) * 160.0 * hit, 0.0), u_cell * 0.6, id);
    float sq = fill(max(abs(q.x), abs(q.y)), u_radius * 0.9);
    float block = step(0.85, hash(floor(p / 60.0) + tt)) * step(0.5, hash(id + tt));
    float base = 0.12 + 0.5 * step(0.5, noise(id * 0.2 + t * 0.5));
    return vec2(sq * (base + hit * 0.8 + block), hit * 0.3);`),

  fx('tunnel', 'Dot tunnel', 'WARP', { density: 50, size: 2.4, glow: 30, chaos: 35 }, `
    float r = length(p) + 1.0;
    float n = 24.0 + floor(u_density * 24.0);
    float z = 220.0 / r + t * 1.5;
    float sa = fract((atan(p.y, p.x) + t * 0.3 * (1.0 + u_chaos) + floor(z) * 0.15 * u_chaos) / 6.2832 * n) - 0.5;
    float d = length(vec2(sa * 6.2832 * r / n, (fract(z) - 0.5) * r * r / 220.0));
    float rad = u_radius * r / 110.0;
    return vec2((fill(d, rad) + halo(d, rad, min(3.1416 * r / n, r * r / 440.0)) * 0.5) * smoothstep(0.0, 60.0, r), 0.0);`),

  fx('vortex', 'Vortex', 'SPIRAL', { density: 62, size: 1.6, glow: 30, chaos: 40 }, `
    float r = length(p);
    float sp = atan(p.y, p.x) * 3.0 + log(r + 1.0) * (4.0 + u_chaos * 4.0) - t * 2.0;
    float arm = pow(1.0 - abs(sin(sp * 0.5)), 3.0) * exp(-r / (min(u_res.x, u_res.y) / u_dpr * 0.5));
    vec2 id; vec2 q = cellOf(rot(t * 0.2) * p, u_cell, id);
    float d = length(q);
    return vec2((fill(d, u_radius) + halo(d, u_radius, u_cell * 0.5)) * (0.06 + arm * 1.2), arm * 0.3);`),

  fx('ripple', 'Drops', 'RIPPLE', { density: 58, size: 1.6, glow: 25, chaos: 45 }, `
    float disp = 0.0;
    for (int i = 0; i < 4; i++) {
      float fi = float(i);
      float period = 3.0 + hash1(fi) * 2.0;
      float tt = t + fi * period * 0.37;
      float cyc = floor(tt / period);
      float ph = fract(tt / period);
      vec2 c = (vec2(hash1(fi + cyc * 7.0), hash1(fi + cyc * 13.0 + 3.0)) - 0.5) * u_res / u_dpr * 0.9;
      float x = length(p - c) - ph * 600.0;
      disp += sin(x * 0.08) * exp(-x * x / 3000.0) * (1.0 - ph);
    }
    vec2 id; vec2 q = cellOf(p, u_cell, id);
    float r = clamp(u_radius * (1.0 + disp * (1.0 + u_chaos * 1.5)), 0.0, u_cell * 0.42);
    float d = length(q);
    return vec2(fill(d, r) * (0.3 + 0.7 * abs(disp)) + halo(d, r, u_cell * 0.5) * abs(disp), max(disp, 0.0) * 0.4);`),

  fx('flow', 'Flow lines', 'FLOW FIELD', { density: 50, size: 1.2, glow: 10, chaos: 45, opacity: 85 }, `
    vec2 q = p * (0.1 / u_cell);
    float v = (fbm(q + vec2(0.0, t * 0.1)) * 3.0 + q.y * 0.3) * 14.0;
    float g = abs(fract(v - 0.5) - 0.5) / max(fwidth(v), 1e-4);
    float w = u_radius * 0.5 * u_dpr * u_scale;
    float dash = fract(dot(p, vec2(0.7)) * 0.01 + noise(q * 3.0) * 2.0 - t * 0.8);
    float pulse = smoothstep(0.0, 0.1, dash) * smoothstep(0.5 + u_chaos * 0.4, 0.2, dash);
    return vec2((1.0 - smoothstep(w, w + 1.0, g)) * (0.15 + 0.85 * pulse), 0.0);`),

  fx('plasma', 'Plasma dither', 'PLASMA', { density: 60, size: 1.8, glow: 15, chaos: 30 }, `
    vec2 q = p * 0.01;
    float v = sin(q.x * 2.0 + t) + sin(q.y * 1.7 - t * 1.3) + sin((q.x + q.y) * 1.3 + t * 0.7)
      + sin(length(q + vec2(sin(t * 0.5), cos(t * 0.4)) * 2.0) * 2.5 - t * 1.6);
    v = v * 0.125 + 0.5 + u_chaos * 0.2 * (noise(q * 8.0 + t) - 0.5);
    float c = u_cell * 0.5;
    vec2 id; vec2 qq = cellOf(p, c, id);
    return vec2(step(bayer(id), v) * fill(length(qq), min(c * 0.45, u_radius)), 0.0);`),

  fx('terrain', 'Grid run', 'TERRAIN', { density: 50, size: 1.4, glow: 20, chaos: 50 }, `
    float y = max(uv.y - 0.42, 1e-3);
    float z = 0.25 / y;
    float x = (uv.x - 0.5) * aspect() * z * 4.0;
    float zz = z + t * 1.2;
    float dx = (0.5 - abs(fract(x) - 0.5)) / max(fwidth(x), 1e-4);
    float dz = (0.5 - abs(fract(zz) - 0.5)) / max(fwidth(zz), 1e-4);
    float w = u_radius * 0.4 * u_dpr;
    float line = max(1.0 - smoothstep(w, w + 1.0, dx), 1.0 - smoothstep(w, w + 1.0, dz));
    float fog = smoothstep(0.0, 0.25, y) * step(0.42, uv.y);
    float hills = 0.4 + 0.6 * fbm(vec2(x * 0.25, zz * 0.25)) * (0.5 + u_chaos);
    return vec2(line * fog * hills, line * fog * step(0.92, hills) * 0.4);`),

  fx('radar', 'Radar', 'PPI SWEEP', { density: 50, size: 1.6, glow: 30, chaos: 40, color: '#91b5ae' }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.45;
    float rr = length(p);
    float inside = step(rr, R0);
    float trail = exp(-mod(t * 1.2 - atan(p.y, p.x), 6.2832) / 6.2832 * 6.0) * inside;
    float rings = 0.0;
    for (int i = 1; i <= 4; i++) rings = max(rings, fill(abs(rr - R0 * float(i) / 4.0), 0.6));
    rings = max(rings, max(fill(abs(p.x), 0.6), fill(abs(p.y), 0.6)) * inside);
    vec2 id; vec2 q = cellOf(p, u_cell * 3.0, id);
    vec2 off = (hash2(id + 4.0) - 0.5) * u_cell * 2.0;
    vec2 bp = (id + 0.5) * u_cell * 3.0 + off;
    float age = mod(t * 1.2 - atan(bp.y, bp.x), 6.2832) / 6.2832;
    float blip = fill(length(q - off), u_radius * 1.5) * step(0.86 - u_chaos * 0.2, hash(id)) * exp(-age * 3.0) * step(length(bp), R0);
    return vec2(rings * 0.25 * (0.4 + trail) + trail * 0.35 + blip, blip * 0.6);`),

  fx('spectrum', 'Spectrum', 'EQ BARS', { density: 40, size: 1.5, glow: 20, chaos: 40 }, `
    float bands = 24.0 + floor(u_density * 24.0);
    float bx = floor(uv.x * bands);
    float fx = fract(uv.x * bands);
    float h = hash1(bx);
    float lvl = 0.25 + 0.6 * pow(0.5 + 0.5 * sin(t * (2.0 + h * 5.0) + h * 30.0), 2.0) * (0.6 + 0.4 * sin(t * 0.7 + bx * 0.3));
    lvl += u_chaos * 0.25 * (noise(vec2(bx, t * 6.0)) - 0.5);
    float segs = 26.0;
    float sy = (1.0 - uv.y) * segs;
    float cellOn = step(0.15, fx) * step(fx, 0.85) * step(0.2, fract(sy));
    float on = step(sy, lvl * segs) * cellOn;
    float peak = step(abs(floor(sy) - floor(lvl * segs) - 1.0), 0.1) * cellOn;
    return vec2(on * (0.35 + 0.65 * sy / segs) + peak, peak * 0.5 + on * step(0.75, sy / segs) * 0.3);`),

  fx('iris', 'Iris', 'APERTURE BLADES', { density: 55, size: 1.5, glow: 20, chaos: 30 }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.42;
    float open = 0.25 + 0.6 * (0.5 + 0.5 * sin(t * 0.9));
    float blades = 6.0 + floor(u_chaos * 3.0);
    float sector = 6.2832 / blades;
    float rr = length(p);
    float poly = rr * cos(mod(atan(p.y, p.x) + open * 1.2, sector) - sector * 0.5) - open * R0;
    float inside = step(0.0, poly) * step(rr, R0);
    vec2 id; vec2 q = cellOf(p, u_cell, id);
    float edge = fill(abs(poly), u_radius * 0.5) * step(rr, R0);
    return vec2(edge + fill(length(q), u_radius) * inside * 0.35 + fill(abs(rr - R0), u_radius * 0.6) * 0.6, edge * 0.3);`),

  fx('vhs', 'Tracking', 'VHS', { density: 55, size: 1.2, glow: 15, chaos: 50, color: '#e7dfce', opacity: 75 }, `
    float pitch = u_cell * 0.3;
    float scan = fill(abs((fract(p.y / pitch) - 0.5) * pitch), u_radius * 0.3);
    float bd = uv.y - fract(-t * 0.15);
    float band = exp(-bd * bd * 300.0);
    float tear = sin(uv.y * 40.0 + t * 8.0) * band * 40.0 * (0.5 + u_chaos) + (noise(vec2(uv.y * 80.0, t * 10.0)) - 0.5) * u_chaos * 12.0;
    float img = smoothstep(0.35, 0.75, fbm((p + vec2(tear, 0.0)) * 0.006 + vec2(t * 0.1, 0.0)));
    float snow = step(0.75, hash(floor(p / 1.5) + floor(t * 30.0))) * band;
    return vec2(scan * (0.1 + 0.7 * img) + snow, band * 0.3 + snow * 0.5);`),

  fx('glyphrain', 'Glyph rain', 'GLYPH STREAM', { density: 50, size: 2, glow: 25, chaos: 40 }, `
    float gp = max(1.0, u_cell * 0.1 * u_radius / 2.0);
    vec2 g = floor(p / gp);
    float col = floor(g.x / 5.0);
    float h = hash(vec2(col, 1.0));
    float yrow = g.y / 7.0 - t * (4.0 + h * 10.0) * (1.0 + u_chaos);
    float row = floor(yrow);
    vec2 lc = vec2(mod(g.x, 5.0), floor(fract(yrow) * 7.0));
    float seglen = 8.0 + h * 20.0;
    float f = fract((row + h * 100.0) / seglen);
    float on = step(0.3 * (1.0 - u_chaos), hash(vec2(col, floor((row + h * 100.0) / seglen))));
    float gl = glyph(int(hash(vec2(col, row) + floor(t * (1.0 + h * 3.0))) * 15.99), lc);
    return vec2(gl * pow(f, 2.0) * on, gl * step(0.97, f) * on);`),

  fx('lissajous', 'Lissajous', 'OSCILLOSCOPE', { density: 50, size: 1.6, glow: 45, chaos: 30, color: '#91b5ae' }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.4;
    float fb = 2.0 + floor(u_chaos * 3.0);
    float best = 1e9, bestS = 0.0;
    vec2 prev = vec2(sin(t * 0.5), 0.0) * R0 * vec2(1.3, 1.0);
    for (int i = 1; i <= 96; i++) {
      float s = float(i) / 96.0;
      float ph = s * 6.2832;
      vec2 cur = vec2(sin(3.0 * ph + t * 0.5), sin(fb * ph)) * R0 * vec2(1.3, 1.0);
      float d = seg(p, prev, cur);
      if (d < best) { best = d; bestS = s; }
      prev = cur;
    }
    float glowT = exp(-fract(fract(t * 0.35) - bestS) * 5.0);
    float line = fill(best, u_radius * 0.5) + halo(best, u_radius * 0.5, R0) * 0.6;
    return vec2(line * (0.2 + 0.8 * glowT), line * glowT * 0.4);`),

  fx('metaball', 'Metaballs', 'BLOB HALFTONE', { density: 62, size: 2.4, glow: 10, chaos: 40 }, `
    vec2 a = vec2(aspect(), 1.0);
    vec2 q0 = uv * a;
    float f = 0.0;
    for (int i = 0; i < 5; i++) {
      float fi = float(i);
      vec2 c = vec2(a.x * (0.5 + 0.4 * sin(t * (0.5 + 0.13 * fi) + fi * 2.3)), 0.5 + 0.38 * cos(t * (0.43 + 0.11 * fi) + fi * 1.7));
      float r = 0.12 + 0.05 * sin(t + fi);
      f += r * r / max(dot(q0 - c, q0 - c), 1e-5);
    }
    float v = smoothstep(0.6, 1.6 + u_chaos, f);
    vec2 id; vec2 q = cellOf(p, u_cell, id);
    return vec2(fill(length(q), u_cell * 0.5 * v * clamp(u_radius / 2.0, 0.4, 1.3)), step(0.98, v) * 0.2);`),

  fx('dissolve', 'Dissolve', 'PIXEL WIPE', { density: 50, size: 1.6, glow: 20, chaos: 50 }, `
    float c = u_cell * 0.6;
    vec2 id; vec2 q = cellOf(p, c, id);
    float local = fract(t * 0.2) * 2.6 - 0.8 - (uv.x * 0.7 + uv.y * 0.5) + (hash(id) - 0.5) * (0.2 + u_chaos * 0.6);
    float on = step(0.0, local);
    on = mod(floor(t * 0.2), 2.0) < 1.0 ? on : 1.0 - on;
    float edge = exp(-abs(local) * 25.0);
    return vec2(fill(max(abs(q.x), abs(q.y)), c * 0.42) * (on * 0.5 + edge), edge * 0.6);`),

  fx('progress', 'Batch progress', 'PROGRESS', { density: 45, size: 1.4, glow: 15, chaos: 45 }, `
    float rowH = u_cell * 1.2;
    float row = floor(p.y / rowH);
    float fy = (fract(p.y / rowH) - 0.5) * rowH;
    float h = hash(vec2(row, 11.0));
    float W = 360.0;
    float x = mod(p.x + h * W, W);
    float segW = u_cell * 0.6;
    float sx = floor(x / segW);
    float fx = mod(x, segW);
    float prog = fract(t * (0.15 + h * 0.35) * (1.0 + u_chaos) + h);
    float filled = step((sx + 1.0) * segW, prog * W);
    float block = step(segW * 0.15, fx) * step(fx, segW * 0.85) * fill(abs(fy), u_radius * 1.2);
    float head = step(abs((sx + 0.5) * segW - prog * W), segW);
    float frame = fill(abs(abs(fy) - u_radius * 2.0), 0.4) * 0.3;
    return vec2(block * (filled * 0.9 + 0.08 + head * 0.5) + frame, block * head * 0.5);`),

  fx('peaking', 'Focus peaking', 'PEAKING', { density: 60, size: 1.4, glow: 20, chaos: 40 }, `
    vec2 q = p * 0.006 + vec2(t * 0.12, t * 0.05);
    float e = 0.02;
    float f0 = fbm(q);
    float grad = length(vec2(fbm(q + vec2(e, 0.0)) - f0, fbm(q + vec2(0.0, e)) - f0)) / e;
    float edge = smoothstep(0.9 - u_chaos * 0.4, 1.6, grad);
    vec2 id; vec2 qq = cellOf(p, u_cell * 0.5, id);
    float dots = fill(length(qq), min(u_radius * 0.8, u_cell * 0.22));
    return vec2(dots * (edge + smoothstep(0.3, 0.8, f0) * 0.12), edge * 0.2);`),

  fx('hyperspace', 'Hyperspace', 'STAR STREAKS', { density: 50, size: 1.6, glow: 30, chaos: 45, color: '#e7dfce' }, `
    float r = length(p);
    float n = 90.0 + u_density * 160.0;
    float sa = (atan(p.y, p.x) / 6.2832 + 0.5) * n;
    float h = hash(vec2(floor(sa), 1.0));
    float z = fract(h * 7.0 + t * (0.5 + h * 1.5) * 0.25);
    float head = z * z * length(u_res) / u_dpr * 0.6 / u_scale;
    float along = smoothstep(head - 20.0 - z * 160.0 * (0.5 + u_chaos), head, r) * step(r, head);
    float line = fill(abs(fract(sa) - 0.5) * 6.2832 * r / n, u_radius * 0.3 * (0.4 + z));
    return vec2(line * along * z * 1.5, line * along * step(0.8, z));`),

  fx('caustics', 'Caustics', 'WATER LIGHT', { density: 65, size: 2, glow: 30, chaos: 30, color: '#91b5ae' }, `
    // The caustic iteration is tuned for coordinates around -250 (as in the classic water shader).
    vec2 q = p * 0.008 - 250.0;
    vec2 i = q;
    float c = 1.0;
    for (int n = 0; n < 4; n++) {
      float tn = t * 0.5 * (1.0 - 3.5 / float(n + 1));
      i = q + vec2(cos(tn - i.x) + sin(tn + i.y), sin(tn - i.y) + cos(tn + i.x));
      c += 1.0 / length(vec2(q.x / (sin(i.x + tn) / 0.005), q.y / (cos(i.y + tn) / 0.005)));
    }
    c = 1.17 - pow(c / 4.0, 1.4);
    float v = clamp(pow(abs(c), 4.0), 0.0, 1.0);
    vec2 id; vec2 qq = cellOf(p, u_cell * 0.5, id);
    return vec2(fill(length(qq), min(u_cell * 0.24, u_radius) * v) + v * 0.15 * u_glow, step(0.8, v) * 0.3);`),

  fx('voronoi', 'Segments', 'AI MASK CELLS', { density: 45, size: 1.4, glow: 15, chaos: 35 }, `
    vec2 q = p / (u_cell * 4.0);
    vec2 ip = floor(q), fp = fract(q);
    float d1 = 8.0, d2 = 8.0;
    vec2 best = vec2(0.0);
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
      vec2 o = vec2(float(x), float(y));
      vec2 r = o + 0.5 + 0.45 * sin(t * (0.6 + u_chaos) + 6.2832 * hash2(ip + o)) - fp;
      float d = dot(r, r);
      if (d < d1) { d2 = d1; d1 = d; best = ip + o; } else if (d < d2) { d2 = d; }
    }
    float edge = fill((sqrt(d2) - sqrt(d1)) * u_cell * 2.0, u_radius * 0.4);
    float sel = step(0.82, hash(best + floor(t * 0.5)));
    float hatch = fill(abs(mod(p.x + p.y + t * 30.0, u_cell * 0.5) - u_cell * 0.25), u_radius * 0.3) * sel * 0.5;
    return vec2(edge * (0.4 + 0.6 * sel) + hatch, sel * edge * 0.3);`),

  fx('lightleak', 'Light leak', 'FILM BURN', { density: 50, size: 1.5, glow: 40, chaos: 40, color: '#ed8a51', opacity: 70 }, `
    vec2 a = vec2(aspect(), 1.0);
    vec2 q = uv * a;
    float l = 0.0;
    for (int i = 0; i < 3; i++) {
      float fi = float(i);
      float ph = fract(0.3 * fi + t * (0.05 + 0.02 * fi));
      vec2 c = vec2(a.x * (0.1 + 0.8 * ph), 0.2 + 0.6 * hash1(fi + floor(0.3 * fi + t * (0.05 + 0.02 * fi))));
      vec2 d = (q - c) * vec2(0.6, 1.0);
      l += exp(-dot(d, d) * (6.0 - u_chaos * 3.0)) * sin(ph * 3.1416) * (0.7 + 0.3 * sin(t * 1.3 + fi * 2.0));
    }
    l += 0.4 * smoothstep(0.35, 0.0, uv.x) * (0.5 + 0.5 * sin(t * 0.8));
    float grain = hash(floor(p / 1.5) + floor(t * 20.0));
    return vec2(clamp(l, 0.0, 1.0) * (0.85 + 0.3 * grain * u_glow), smoothstep(0.7, 1.0, l) * 0.6);`),

  fx('rackfocus', 'Rack focus', 'DEPTH OF FIELD', { density: 50, size: 1.8, glow: 10, chaos: 40 }, `
    vec2 id; vec2 q = cellOf(p, u_cell, id);
    float blur = abs(uv.x + (hash(id) - 0.5) * u_chaos * 0.3 - (0.5 + 0.45 * sin(t * 0.6))) * 3.0;
    float r = min(u_radius * (1.0 + blur * 2.5), u_cell * 0.45);
    float soft = px + blur * u_radius * 2.0;
    float d = length(q);
    float disc = smoothstep(r + soft, r - soft, d) / (1.0 + blur * 2.0);
    float ring = smoothstep(soft + 0.8, 0.0, abs(d - r)) * blur * 0.3 / (1.0 + blur);
    return vec2(disc + ring, step(blur, 0.05) * 0.3 * fill(d, u_radius));`),

  fx('ign', 'Blue dither', 'IGN DITHER', { density: 60, size: 2, glow: 0, chaos: 30, opacity: 85 }, `
    float c = max(u_cell * 0.3, 2.0);
    vec2 id; vec2 q = cellOf(p, c, id);
    float on = step(ign(id + floor(t * 2.0) * u_chaos * 7.0), tone(p, uv, t));
    return vec2(on * fill(max(abs(q.x), abs(q.y)), c * 0.5 * clamp(u_radius / 2.0, 0.4, 1.0)), 0.0);`),

  fx('cmyk', 'CMYK screen', 'AM SCREEN', { density: 55, size: 2.3, glow: 0, chaos: 35, opacity: 80 }, `
    const float ANG[4] = float[4](0.2618, 1.309, 0.0, 0.7854);
    const float LVL[4] = float[4](0.55, 0.75, 0.35, 1.0);
    float ink = 0.0;
    for (int i = 0; i < 4; i++) {
      float fi = float(i);
      vec2 id; vec2 q = cellOf(rot(ANG[i]) * p, u_cell * 0.8, id);
      float v = tone(rot(-ANG[i]) * ((id + 0.5) * u_cell * 0.8) + fi * 90.0, uv, t + fi * 1.7);
      ink = max(ink, fill(length(q), u_cell * 0.4 * sqrt(v) * clamp(u_radius / 2.3, 0.4, 1.3)) * LVL[i]);
    }
    return vec2(ink, 0.0);`),

  fx('engrave', 'Engraving', 'LINE SCREEN', { density: 55, size: 1.6, glow: 0, chaos: 40, opacity: 85, color: '#e7dfce' }, `
    float pitch = u_cell * 0.5;
    float y = p.y + sin(p.x * 0.02 + t) * 6.0 * u_chaos;
    float fy = (fract(y / pitch) - 0.5) * pitch;
    return vec2(fill(abs(fy), pitch * 0.5 * tone(p, uv, t) * clamp(u_radius / 1.5, 0.5, 1.4)), 0.0);`),

  fx('hatch', 'Crosshatch', 'HATCHING', { density: 50, size: 1.4, glow: 0, chaos: 30, opacity: 80, color: '#e7dfce' }, `
    const vec2 DIRS[4] = vec2[4](vec2(0.7071, 0.7071), vec2(0.7071, -0.7071), vec2(1.0, 0.0), vec2(0.0, 1.0));
    float v = tone(p, uv, t);
    float pitch = u_cell * 0.45;
    float ink = 0.0;
    for (int i = 0; i < 4; i++) {
      float s = dot(p, DIRS[i]) / pitch;
      ink = max(ink, step(float(i) * 0.22 + 0.08, v) * fill(abs(fract(s) - 0.5) * pitch, u_radius * 0.3));
    }
    return vec2(ink, 0.0);`),

  fx('bayer8', 'Bayer 8×8', 'ORDERED DITHER', { density: 55, size: 2, glow: 0, chaos: 40, opacity: 85 }, `
    float c = u_cell * 0.35;
    vec2 id; vec2 q = cellOf(p, c, id);
    vec2 cc = (id + 0.5) * c;
    float v = 0.5 + 0.5 * sin(length(cc) * 0.02 - t * 1.4 + sin(atan(cc.y, cc.x) * 3.0 + t * 0.5) * u_chaos * 2.0);
    v *= smoothstep(1.0, 0.2, length(uv - 0.5) * 1.4);
    return vec2(step(bayer8(id), v) * fill(max(abs(q.x), abs(q.y)), c * 0.5 * clamp(u_radius / 2.0, 0.4, 1.0)), 0.0);`),

  fx('stipple', 'Stipple', 'STIPPLE', { density: 60, size: 1.4, glow: 0, chaos: 30, opacity: 85 }, `
    float c = max(u_cell * 0.4, 3.0);
    vec2 id; vec2 q = cellOf(p, c, id);
    vec2 off = (hash2(id + floor(t * 3.0 * u_chaos)) - 0.5) * c * 0.6;
    float on = step(hash(id * 1.37), pow(tone(p, uv, t), 1.4));
    return vec2(on * fill(length(q - off), min(u_radius * 0.9, c * 0.3)), 0.0);`),

  fx('fourtone', '4-tone', 'GAME BOY', { density: 55, size: 2, glow: 0, chaos: 30, opacity: 90, color: '#91b5ae' }, `
    float c = u_cell * 0.35;
    vec2 id; vec2 q = cellOf(p, c, id);
    float level = min(floor(tone(p, uv, t) * 3.0 + bayer(id)), 3.0) / 3.0;
    return vec2(level * fill(max(abs(q.x), abs(q.y)), c * 0.46), 0.0);`),

  fx('fire', 'Pixel fire', 'PIXEL FIRE', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 90, color: '#ed8a51' }, `
    vec2 centre, local;
    vec2 g = pixelGrid(uv, max(2.0, u_cell * 0.25 * u_radius / 1.5), centre, local);
    float heat = fbm(vec2(g.x * 0.12, g.y * 0.09 + t * 2.2)) * 1.6 * pow(centre.y, 2.0 - u_chaos) - 0.25;
    float lvl = clamp(floor(heat * 4.0) / 3.0, 0.0, 1.0);
    return vec2(lvl * pixelSq(local), step(0.99, lvl) * 0.35 * pixelSq(local));`),

  fx('invaders', 'Invaders', 'SPRITES', { density: 50, size: 1.5, glow: 0, chaos: 30, opacity: 85 }, `
    vec2 centre, local;
    vec2 g = pixelGrid(uv, max(2.0, u_cell * 0.2 * u_radius / 1.5), centre, local);
    float beat = floor(t * 2.0);
    float shift = mod(beat, 16.0);
    vec2 gg = g - vec2(shift < 8.0 ? shift : 16.0 - shift, 0.0);
    vec2 sid = floor(gg / 8.0);
    vec2 sp = mod(gg, 8.0) - 1.0;
    float inside = step(0.0, sp.x) * step(sp.x, 4.0) * step(0.0, sp.y) * step(sp.y, 4.0);
    // Five columns mirrored around the middle; the bottom row flips every beat (legs).
    float col = sp.x < 2.5 ? sp.x : 4.0 - sp.x;
    float bit = step(0.5, hash(sid * 3.1 + vec2(col, sp.y) + (sp.y > 3.5 ? mod(beat, 2.0) * 11.0 : 0.0)));
    float alive = step(u_chaos * 0.5, hash(sid + 0.7));
    return vec2(bit * inside * alive * pixelSq(local) * (0.6 + 0.4 * hash(sid + 2.0)), 0.0);`),

  fx('identicon', 'Identicons', 'IDENTICON', { density: 50, size: 1.5, glow: 0, chaos: 30, opacity: 85 }, `
    vec2 centre, local;
    vec2 g = pixelGrid(uv, max(2.0, u_cell * 0.18 * u_radius / 1.5), centre, local);
    vec2 sid = floor(g / 7.0);
    vec2 sp = mod(g, 7.0) - 1.0;
    float inside = step(0.0, sp.x) * step(sp.x, 4.0) * step(0.0, sp.y) * step(sp.y, 4.0);
    float col = sp.x < 2.5 ? sp.x : 4.0 - sp.x;
    float gen = floor(t * (0.3 + u_chaos * 0.6) + hash(sid) * 4.0);
    float bit = step(0.5, hash(sid * 1.7 + vec2(col, sp.y) * 3.3 + gen * 13.0)) * inside;
    float lvl = 0.35 + 0.65 * hash(sid + gen);
    return vec2(bit * pixelSq(local) * lvl, step(0.93, lvl) * bit * 0.3);`),

  fx('pixelsea', 'Pixel sea', 'PIXEL WAVES', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 85, color: '#91b5ae' }, `
    vec2 centre, local;
    vec2 g = pixelGrid(uv, max(2.0, u_cell * 0.25 * u_radius / 1.5), centre, local);
    float h = 0.55 + 0.12 * sin(centre.x * 9.0 + t * 1.2) + 0.06 * sin(centre.x * 23.0 - t * 1.7) * (0.5 + u_chaos);
    float depth = centre.y - h;
    float lvl = step(0.0, depth) * (depth < 0.02 ? 1.0 : step(bayer(g), 0.6 - depth * 1.5) * 0.6 + 0.15);
    float foam = step(abs(depth), 0.012) * step(0.6, hash(g + floor(t * 4.0)));
    return vec2(max(lvl, foam) * pixelSq(local), foam * 0.4);`),

  fx('mosaic', 'Pixelate', 'MOSAIC', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 85 }, `
    float k = floor(2.0 + 6.0 * (0.5 + 0.5 * sin(t * 0.6)));
    vec2 centre, local;
    vec2 g = pixelGrid(uv, max(2.0, u_cell * 0.15 * u_radius / 1.5) * k, centre, local);
    float v = floor(smoothstep(0.3, 0.75, fbm(centre * vec2(aspect(), 1.0) * 3.0 + vec2(t * 0.15, -t * 0.08))) * 4.0) / 3.0;
    return vec2(clamp(v, 0.0, 1.0) * pixelSq(local), 0.0);`),

  fx('snow', 'Pixel snow', 'PIXEL SNOW', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 85, color: '#e7dfce' }, `
    float ink = 0.0;
    for (int layer = 0; layer < 3; layer++) {
      float fl = float(layer);
      vec2 cells = u_res / (max(2.0, u_cell * 0.15 * u_radius / 1.5) * (1.0 + fl) * u_dpr * u_scale);
      vec2 q = uv * cells + vec2(sin(t * 0.7 + fl) * 2.0 * u_chaos, -t * (3.0 + fl * 4.0));
      float on = step(0.985 - u_density * 0.03, hash(floor(q) + fl * 17.0));
      ink = max(ink, on * pixelSq(fract(q) - 0.5) * (0.35 + fl * 0.3));
    }
    return vec2(ink, 0.0);`),

  fx('aurora', 'Aurora', 'AURORA', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 80, color: '#91b5ae' }, `
    float ink = 0.0;
    for (int i = 0; i < 3; i++) {
      float fi = float(i);
      float y0 = 0.28 + 0.12 * fi + 0.08 * sin(uv.x * 3.0 + t * 0.5 + fi * 2.0) + 0.1 * (fbm(vec2(uv.x * 2.0 + fi, t * 0.2)) - 0.5);
      float d = uv.y - y0;
      float curtain = d < 0.0 ? exp(d * (6.0 - u_chaos * 3.0)) : exp(-d * 40.0);
      float rays = 0.6 + 0.4 * sin(uv.x * (40.0 + fi * 13.0) + fbm(vec2(uv.x * 4.0, t * 0.3)) * 6.0 + t);
      ink += curtain * rays * (0.5 - 0.12 * fi);
    }
    ink = clamp(ink, 0.0, 1.0);
    return vec2(ink + (ign(gl_FragCoord.xy) - 0.5) / 64.0, smoothstep(0.8, 1.0, ink) * 0.3);`),

  fx('mesh', 'Mesh gradient', 'MESH', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 75 }, `
    vec2 a = vec2(aspect(), 1.0);
    float num = 0.0, den = 0.0;
    for (int i = 0; i < 5; i++) {
      float fi = float(i);
      vec2 c = vec2(a.x * (0.5 + 0.45 * sin(t * (0.3 + 0.07 * fi) + fi * 1.9)), 0.5 + 0.45 * cos(t * (0.25 + 0.06 * fi) + fi * 2.7));
      float w = 1.0 / (0.02 + dot(uv * a - c, uv * a - c) * (3.0 + u_chaos * 6.0));
      num += w * hash1(fi + 3.0);
      den += w;
    }
    float v = smoothstep(0.1, 0.9, num / den);
    return vec2(v * 0.85 + (ign(gl_FragCoord.xy) - 0.5) / 48.0, smoothstep(0.85, 1.0, v) * 0.3);`),

  fx('conic', 'Conic sweep', 'CONIC', { density: 50, size: 1.5, glow: 20, chaos: 30, opacity: 75 }, `
    float steps = mix(64.0, 5.0, u_chaos);
    float v = floor(fract(atan(p.y, p.x) / 6.2832 + 0.5 + t * 0.08) * steps) / steps;
    float fall = smoothstep(1.1, 0.0, length(p) / (length(u_res) / u_dpr * 0.5));
    return vec2(v * fall, smoothstep(0.9, 1.0, v) * fall * 0.3);`),

  fx('retrosun', 'Retro sun', 'BANDS', { density: 50, size: 1.5, glow: 40, chaos: 40, opacity: 85, color: '#ed8a51' }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.32;
    vec2 c = vec2(0.0, R0 * 0.25);
    float d = length(p - c);
    float y = (p.y - c.y) / R0;
    float s = fract(y * (7.0 + floor(u_chaos * 6.0)) * 0.5 - t * 0.4);
    // Gaps widen toward the bottom of the disc.
    float cut = step(smoothstep(-0.2, 1.0, y) * 0.7, s);
    float shade = mix(1.0, 0.45, clamp(y * 0.5 + 0.5, 0.0, 1.0));
    float disc = fill(d, R0) * cut;
    return vec2(disc * shade + halo(d, R0, R0 * 3.0) * 0.4, disc * smoothstep(0.2, -0.8, y) * 0.35);`),

  fx('spotlight', 'Spotlight', 'SPOTLIGHT', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 70, color: '#e7dfce' }, `
    vec2 a = vec2(aspect(), 1.0);
    vec2 c = vec2(a.x * (0.5 + 0.35 * sin(t * 0.4)), 0.5 + 0.25 * sin(t * 0.53 + 1.0));
    float r = 0.35 + 0.08 * sin(t * 1.1) + u_chaos * 0.1 * (noise(vec2(t * 2.0)) - 0.5);
    float d = length(uv * a - c) / r;
    float v = exp(-d * d * 1.6) * smoothstep(1.2, 0.3, length(uv - 0.5));
    return vec2(v * 0.9 + (ign(gl_FragCoord.xy) - 0.5) / 48.0, smoothstep(0.85, 1.0, v) * 0.35);`),

  fx('grainy', 'Grainy gradient', 'GRAIN GRADIENT', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 80 }, `
    float g = dot(uv - 0.5, vec2(cos(t * 0.15), sin(t * 0.15))) * 1.2 + 0.5;
    g = mix(g, fbm(uv * 2.5 + t * 0.1), 0.35);
    float n = hash(floor(p / max(u_radius * 0.6, 0.8)) + floor(t * 12.0) * u_chaos);
    return vec2(smoothstep(0.15, 0.95, clamp(g + (n - 0.5) * (0.25 + u_chaos * 0.5), 0.0, 1.0)), 0.0);`),

  fx('murmuration', 'Murmuration', 'FLOCK', { density: 62, size: 1.5, glow: 25, chaos: 60 }, `
    vec2 ip = floor(p / u_cell);
    float ink = 0.0;
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
      vec2 c = (ip + vec2(float(x), float(y)) + 0.5) * u_cell;
      vec2 flow = clamp((vec2(fbm(c * 0.003 + vec2(t * 0.25, 0.0)), fbm(c * 0.003 + vec2(5.2, t * 0.25))) - 0.5) * 2.5, -0.5, 0.5);
      float d = length(p - c - flow * u_cell * (0.4 + 0.6 * u_chaos));
      ink = max(ink, fill(d, u_radius) + halo(d, u_radius, u_cell * 0.5));
    }
    return vec2(ink * (0.35 + 0.65 * blobs(uv, t)), 0.0);`),

  fx('magnet', 'Magnet', 'FIELD LENS', { density: 58, size: 1.6, glow: 30, chaos: 50 }, `
    vec2 m = vec2(sin(t * 0.5) * 0.35, cos(t * 0.37) * 0.3) * u_res / u_dpr;
    vec2 ip = floor(p / u_cell);
    float ink = 0.0;
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
      vec2 c = (ip + vec2(float(x), float(y)) + 0.5) * u_cell;
      vec2 v = c - m;
      float f = exp(-dot(v, v) / 25600.0);
      float r = min(u_radius * (1.0 + 1.5 * f), u_cell * 0.45);
      float d = length(p - c - normalize(v + vec2(1e-4)) * u_cell * 0.5 * f * (0.5 + 0.5 * u_chaos));
      ink = max(ink, fill(d, r) + halo(d, r, u_cell * 0.5) * f);
    }
    float fp = exp(-dot(p - m, p - m) / 48400.0);
    return vec2(ink * (0.2 + 0.8 * fp), fp * 0.2 * ink);`),

  fx('globe', 'Globe', 'WIREFRAME', { density: 50, size: 1.4, glow: 20, chaos: 40, color: '#91b5ae' }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.38;
    vec2 q = p / R0;
    float r2 = dot(q, q);
    float z = sqrt(max(1.0 - r2, 0.0));
    float a = t * 0.4, tilt = 0.35 + 0.2 * sin(t * 0.3) * u_chaos;
    float w = u_radius * 0.3 * u_dpr;
    float ink = 0.0;
    for (int side = 0; side < 2; side++) {
      vec3 n = vec3(q.x, -q.y, side == 0 ? z : -z);
      n.yz = mat2(cos(tilt), sin(tilt), -sin(tilt), cos(tilt)) * n.yz;
      n.xz = mat2(cos(a), sin(a), -sin(a), cos(a)) * n.xz;
      float lat = asin(clamp(n.y, -1.0, 1.0)) / 3.1416 * 10.0;
      float lon = atan(n.x, n.z) / 6.2832 * 20.0;
      float dl = abs(fract(lat - 0.5) - 0.5) / max(fwidth(lat), 1e-4);
      float dn = abs(fract(lon - 0.5) - 0.5) / max(fwidth(lon), 1e-4);
      float line = max(1.0 - smoothstep(w, w + 1.0, dl), 1.0 - smoothstep(w, w + 1.0, dn));
      ink = max(ink, line * (side == 0 ? 1.0 : 0.22));
    }
    return vec2(max(ink * step(r2, 1.0), fill(abs(sqrt(r2) - 1.0) * R0, u_radius * 0.4)), 0.0);`),

  fx('cube', 'Wire cubes', 'WIREFRAME', { density: 50, size: 1.4, glow: 35, chaos: 40 }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.22;
    float best = 1e9;
    for (int k = 0; k < 2; k++) {
      float dir = k == 0 ? 1.0 : -1.0 - u_chaos;
      float a = t * 0.5 * dir, b = t * 0.37 * dir;
      mat3 ry = mat3(cos(a), 0.0, -sin(a), 0.0, 1.0, 0.0, sin(a), 0.0, cos(a));
      mat3 rx = mat3(1.0, 0.0, 0.0, 0.0, cos(b), sin(b), 0.0, -sin(b), cos(b));
      float size = k == 0 ? 1.0 : 0.5;
      vec2 P[8];
      for (int i = 0; i < 8; i++) {
        vec3 v = rx * ry * (vec3((i & 1) == 1 ? 1.0 : -1.0, (i & 2) == 2 ? 1.0 : -1.0, (i & 4) == 4 ? 1.0 : -1.0) * size);
        P[i] = v.xy * R0 * 3.0 / (v.z + 4.0);
      }
      for (int i = 0; i < 8; i++) for (int e = 0; e < 3; e++) {
        int j = i ^ (1 << e);
        if (j > i) best = min(best, seg(p, P[i], P[j]));
      }
    }
    return vec2(fill(best, u_radius * 0.4) + halo(best, u_radius * 0.4, R0) * 0.6, 0.0);`),

  fx('harmonograph', 'Harmonograph', 'PENDULUM', { density: 50, size: 1.2, glow: 35, chaos: 40, color: '#e7dfce' }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.4;
    float f = 2.0 + 0.02 * u_chaos;
    float best = 1e9;
    vec2 prev = vec2(0.0);
    for (int i = 0; i <= 160; i++) {
      float s = float(i) / 160.0 * 30.0;
      float decay = exp(-s * 0.06);
      vec2 pt = vec2(sin(s * f + t * 0.3) + 0.5 * sin(s * 3.0 + 1.0), sin(s * 3.02) + 0.5 * sin(s * 2.0 + t * 0.2)) * decay * R0 * 0.7;
      if (i > 0) best = min(best, seg(p, prev, pt));
      prev = pt;
    }
    return vec2(fill(best, u_radius * 0.35) + halo(best, u_radius * 0.35, R0) * 0.5, 0.0);`),

  fx('strings', 'Strings', 'STANDING WAVES', { density: 50, size: 1.6, glow: 40, chaos: 50, color: '#e7dfce' }, `
    float ink = 0.0;
    for (int i = 0; i < 6; i++) {
      float fi = float(i);
      float amp = 0.035 * exp(-mod(t + fi * 0.7, 3.0 + fi * 0.3) * 1.5) * (0.5 + u_chaos);
      float y = (fi + 1.0) / 7.0 + amp * sin(uv.x * 3.1416) * cos(t * (30.0 + fi * 6.0));
      float d = abs(uv.y - y) * u_res.y / u_dpr;
      float w = u_radius * 0.25 * (1.0 + fi * 0.15);
      ink = max(ink, fill(d, w) + halo(d, w, 40.0) * 0.6 * (0.3 + amp * 30.0));
    }
    return vec2(ink, 0.0);`),

  fx('maze', 'Maze', '10 PRINT', { density: 50, size: 1.4, glow: 15, chaos: 40 }, `
    vec2 id; vec2 q = cellOf(p, u_cell * 1.2, id);
    float s = hash(id + floor(t * 0.8 + hash(id) * 6.0) * 13.0) > 0.5 ? 1.0 : -1.0;
    return vec2(fill(abs(q.x - s * q.y) / 1.4142, u_radius * 0.5) * (0.25 + 0.75 * blobs(uv, t)), 0.0);`),

  fx('waveform', 'Waveform', 'AUDIO CLIP', { density: 55, size: 1.5, glow: 20, chaos: 40 }, `
    float colW = max(2.0, u_cell * 0.2);
    float tt = floor(p.x / colW) * 0.04 + t * 2.0;
    float amp = (0.2 + 0.8 * fbm(vec2(tt * 0.6, 3.0))) * (0.6 + 0.4 * sin(tt * 0.9)) * (0.4 + 0.6 * pow(1.0 - fract(tt * 0.5), 3.0 - u_chaos * 2.0));
    float bar = fill(abs(fract(p.x / colW) - 0.5) * colW, colW * 0.3) * step(abs(uv.y - 0.5), amp * 0.4);
    float head = fill(abs(p.x), 0.7);
    return vec2(bar * (0.35 + 0.65 * step(p.x, 0.0)) + head, head * 0.4);`),

  fx('sequencer', 'Sequencer', 'STEP GRID', { density: 50, size: 1.5, glow: 20, chaos: 40 }, `
    float cs = u_cell * 1.3;
    vec2 g = floor(p / cs);
    vec2 local = (fract(p / cs) - 0.5) * cs;
    float col = mod(g.x, 16.0), row = mod(g.y, 8.0);
    float on = step(0.7 - u_chaos * 0.25, hash(vec2(col, row) + floor(g / vec2(16.0, 8.0)) * 7.0));
    float head = step(abs(col - mod(floor(t * 4.0), 16.0)), 0.1);
    float pad = sdBox(local, vec2(cs * 0.36)) - cs * 0.04;
    float body = fill(pad, 0.0);
    return vec2(max(body * on * (0.45 + 0.55 * head), fill(abs(pad), 0.5) * 0.3 + head * body * 0.12), on * head * 0.4);`),

  fx('spinners', 'Spinners', 'LOADING', { density: 50, size: 1.5, glow: 20, chaos: 30 }, `
    float cs = u_cell * 3.0;
    vec2 id; vec2 q = cellOf(p, cs, id);
    float h = hash(id);
    float ink = 0.0;
    for (int k = 0; k < 8; k++) {
      float fk = float(k);
      vec2 c = vec2(cos(fk * 0.7854), sin(fk * 0.7854)) * cs * 0.28;
      float age = fract(fk / 8.0 - t * (0.8 + h * 0.8) * (h > 0.5 ? 1.0 : -1.0));
      ink = max(ink, fill(length(q - c), u_radius * (0.6 + 0.6 * (1.0 - age))) * pow(1.0 - age, 2.0));
    }
    return vec2(ink * step(u_chaos * 0.5, hash(id + 3.0)), 0.0);`),

  fx('ecg', 'ECG', 'MONITOR', { density: 50, size: 1.6, glow: 40, chaos: 30, color: '#91b5ae' }, `
    float ph = fract(uv.x * 3.0 + 0.1);
    float y = 0.05 * exp(-pow((ph - 0.2) / 0.03, 2.0)) - 0.04 * exp(-pow((ph - 0.36) / 0.008, 2.0)) + 0.3 * exp(-pow((ph - 0.4) / 0.012, 2.0))
      - 0.08 * exp(-pow((ph - 0.44) / 0.01, 2.0)) + 0.08 * exp(-pow((ph - 0.65) / 0.05, 2.0));
    y *= 1.0 + u_chaos * (hash1(floor(uv.x * 3.0 + 0.1)) - 0.5);
    float F = (uv.y - (0.62 - y)) * u_res.y;
    float d = abs(F) / max(length(vec2(dFdx(F), dFdy(F))), 1e-4) / u_dpr;
    float age = fract(fract(t * 0.25) - uv.x);
    float G = u_cell * 2.0;
    vec2 gg = (0.5 - abs(fract(p / G) - 0.5)) * G;
    float line = fill(d, u_radius * 0.4) + halo(d, u_radius * 0.4, 30.0) * 0.6;
    return vec2(line * exp(-age * 2.5) * step(age, 0.97) + fill(min(gg.x, gg.y), 0.4) * 0.08, fill(d, u_radius * 0.4) * step(age, 0.02) * 0.6);`),

  fx('horizon', 'Horizon level', 'GEOMETRY', { density: 50, size: 1.4, glow: 10, chaos: 40, color: '#e7dfce' }, `
    vec2 q = rot(sin(t * 0.5) * 0.25 * (0.4 + u_chaos)) * p;
    float W = u_res.x / u_dpr, H = u_res.y / u_dpr;
    float thirds = max(max(fill(abs(uv.x - 1.0 / 3.0) * W, 0.5), fill(abs(uv.x - 2.0 / 3.0) * W, 0.5)), max(fill(abs(uv.y - 1.0 / 3.0) * H, 0.5), fill(abs(uv.y - 2.0 / 3.0) * H, 0.5)));
    float G = u_cell * 3.0;
    vec2 gg = (0.5 - abs(fract(q / G) - 0.5)) * G;
    float horizon = fill(abs(q.y), u_radius * 0.5);
    float ticks = fill(abs(mod(q.x + 10.0, 20.0) - 10.0), 0.5) * step(abs(q.y), mix(5.0, 11.0, step(abs(mod(q.x + 50.0, 100.0) - 50.0), 1.0)));
    float ring = fill(abs(length(p) - 36.0), 0.6);
    return vec2(max(max(thirds * 0.35, fill(min(gg.x, gg.y), 0.4) * 0.12), max(horizon, max(ticks, ring * 0.7))), horizon * 0.3);`),

  fx('skyline', 'Skyline', 'PIXEL CITY', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 90 }, `
    vec2 cells = u_res / (max(2.0, u_cell * 0.18 * u_radius / 1.5) * u_dpr * u_scale);
    vec2 g = floor(uv * cells);
    float gy = cells.y - 1.0 - g.y;
    float ink = 0.0;
    for (int layer = 0; layer < 2; layer++) {
      float fl = float(layer);
      float gx = g.x + floor(t * (2.0 + fl * 4.0));
      float b = floor(gx / 9.0), lx = mod(gx, 9.0);
      float hgt = floor((0.25 + 0.45 * hash(vec2(b, fl))) * cells.y * (0.6 + 0.4 * fl));
      float body = step(lx, 7.0) * step(gy, hgt);
      float win = step(1.0, lx) * step(lx, 6.0) * step(0.5, mod(lx, 2.0)) * step(0.5, mod(gy, 2.0)) * step(gy, hgt - 2.0);
      float lit = step(0.55 - u_chaos * 0.2, hash(vec2(gx, gy) + floor(t * 0.4 + hash(vec2(b, 9.0)) * 5.0)));
      float v = body * (win * lit > 0.5 ? 0.5 + 0.5 * fl : 0.14 + 0.14 * fl);
      ink = body > 0.5 ? v : ink;
    }
    return vec2(ink * pixelSq(fract(uv * cells) - 0.5), 0.0);`),

  fx('pong', 'Pong', 'ARCADE', { density: 50, size: 1.5, glow: 0, chaos: 30, opacity: 90 }, `
    vec2 grid = u_res / (max(3.0, u_cell * 0.4 * u_radius / 1.5) * u_dpr * u_scale);
    vec2 cells = floor(grid);
    vec2 g = floor(uv * grid);
    float sp = 1.0 + u_chaos;
    vec2 ball = floor(vec2(abs(fract(t * 0.23 * sp) * 2.0 - 1.0) * (cells.x - 7.0) + 3.0, abs(fract(t * 0.31 * sp + 0.3) * 2.0 - 1.0) * (cells.y - 3.0) + 1.0));
    float lp = clamp(ball.y + floor(sin(t * 1.3) * 2.0), 2.0, cells.y - 3.0);
    float rp = clamp(ball.y - floor(sin(t * 1.1) * 2.0), 2.0, cells.y - 3.0);
    float on = step(length(g - ball), 0.1);
    on = max(on, step(abs(g.x - 1.0), 0.1) * step(abs(g.y - lp), 2.1));
    on = max(on, step(abs(g.x - cells.x + 2.0), 0.1) * step(abs(g.y - rp), 2.1));
    float mid = floor(cells.x * 0.5);
    float net = step(abs(g.x - mid), 0.1) * step(mod(g.y, 2.0), 0.5) * 0.4;
    float score = glyph(int(mod(floor(t * 0.15), 10.0)), g - vec2(mid - 5.0, 1.0)) + glyph(int(mod(floor(t * 0.11 + 3.0), 10.0)), g - vec2(mid + 3.0, 1.0));
    float sq = pixelSq(fract(uv * grid) - 0.5);
    return vec2(max(max(on, net), score * 0.7) * sq, on * 0.2 * sq);`),

  fx('lavalamp', 'Lava lamp', 'BLOBS', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 80, color: '#ed8a51' }, `
    vec2 a = vec2(aspect(), 1.0);
    vec2 q = uv * a;
    float f = 0.03 / max(1.04 - uv.y, 0.01);
    for (int i = 0; i < 6; i++) {
      float fi = float(i);
      vec2 c = vec2(a.x * (0.15 + 0.7 * hash1(fi)) + 0.05 * sin(t * 0.3 + fi), 1.1 - fract(t * (0.04 + 0.03 * hash1(fi + 2.0)) + hash1(fi + 4.0)) * 1.3);
      float r = 0.07 + 0.06 * hash1(fi + 6.0);
      f += r * r / max(dot(q - c, q - c), 1e-5);
    }
    float v = smoothstep(0.8, 1.2 + u_chaos * 0.5, f);
    return vec2(max(v, smoothstep(0.4, 1.0, f) * 0.25) + (ign(gl_FragCoord.xy) - 0.5) / 64.0, v * 0.15);`),

  fx('clouds', 'Clouds', 'SKY', { density: 50, size: 1.5, glow: 20, chaos: 40, opacity: 70, color: '#e7dfce' }, `
    vec2 q = p * 0.004 + vec2(t * 0.05, 0.0);
    float c = fbm(q + fbm(q * 2.0 + t * 0.03) * 0.5);
    float v = smoothstep(0.45 - u_chaos * 0.1, 0.8, c);
    return vec2(max(v * 0.9, (1.0 - uv.y) * 0.25) + (ign(gl_FragCoord.xy) - 0.5) / 64.0, smoothstep(0.75, 0.95, c) * 0.3);`),

  fx('inkdrop', 'Ink drop', 'INK IN WATER', { density: 50, size: 1.5, glow: 20, chaos: 50, opacity: 85 }, `
    vec2 q = p * 0.003;
    vec2 w = vec2(fbm(q + vec2(0.0, t * 0.1)), fbm(q + vec2(5.2, 1.3) - t * 0.08));
    float v = fbm(q + w * (2.0 + u_chaos * 2.0) + t * 0.05);
    return vec2(smoothstep(0.45, 0.75, v) * 0.9 + (ign(gl_FragCoord.xy) - 0.5) / 64.0, smoothstep(0.7, 0.9, v) * 0.2);`),

  fx('morse', 'Morse', 'TELEGRAPH', { density: 50, size: 1.5, glow: 20, chaos: 40 }, `
    float rowH = u_cell * 1.4;
    float row = floor(p.y / rowH);
    float fy = (fract(p.y / rowH) - 0.5) * rowH;
    float unit = u_cell * 0.45;
    float u = floor((p.x + t * 60.0 * (0.5 + hash(vec2(row, 2.0)))) / unit);
    float type = hash(vec2(floor(u / 4.0), row)), s = mod(u, 4.0);
    float on = type < 0.4 ? step(s, 0.5) : (type < 0.75 ? step(s, 2.5) : 0.0);
    return vec2(fill(abs(fy), u_radius * 0.8) * on * (0.3 + 0.7 * blobs(uv, t)), 0.0);`),

  fx('barcode', 'Barcode', 'SCANNER', { density: 50, size: 1.5, glow: 20, chaos: 40 }, `
    float rowH = u_cell * 5.0;
    float row = floor(p.y / rowH);
    float fy = (fract(p.y / rowH) - 0.5) * rowH;
    float b = floor((p.x + t * 40.0 * (hash(vec2(row, 1.0)) - 0.5) * 2.0) / max(1.0, u_radius * 0.8));
    float on = step(0.5, hash(vec2(b, row))) * step(mod(b, 48.0), 39.5) * step(abs(fy), rowH * 0.32);
    float laser = fill(abs(uv.y - (0.5 + 0.4 * sin(t * 0.9))) * u_res.y / u_dpr, 0.8);
    return vec2(max(on * 0.85, laser), laser * 0.6);`),

  fx('moon', 'Dither moon', 'LIT SPHERE', { density: 55, size: 1.5, glow: 0, chaos: 40, opacity: 90, color: '#e7dfce' }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.35;
    vec2 q = p / R0;
    float r2 = dot(q, q);
    vec3 n = vec3(q.x, -q.y, sqrt(max(1.0 - r2, 0.0)));
    vec3 L = normalize(vec3(cos(t * 0.4), 0.3, sin(t * 0.4)));
    vec3 tn = n;
    tn.xz = mat2(cos(t * 0.15), sin(t * 0.15), -sin(t * 0.15), cos(t * 0.15)) * tn.xz;
    float lam = max(dot(n, L), 0.0) * (0.7 + 0.3 * fbm(tn.xy * 3.0 + tn.z * 2.0) * (1.0 + u_chaos));
    float c = u_cell * 0.3;
    vec2 id; vec2 cc = cellOf(p, c, id);
    return vec2(step(bayer8(id), lam) * step(r2, 1.0) * fill(max(abs(cc.x), abs(cc.y)), c * 0.46), 0.0);`),

  fx('kaleido', 'Kaleidoscope', 'TRIP', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    float r = length(p);
    float n = 6.0 + floor(u_chaos * 6.0);
    float sector = 6.2832 / n;
    float a = abs(mod(atan(p.y, p.x) + t * 0.15, sector) - sector * 0.5);
    vec2 q = vec2(cos(a), sin(a)) * r * 0.006 * (1.5 - u_density * 0.8) + vec2(t * 0.2, 0.0);
    float v = fbm(q * 3.0 + fbm(q * 2.0 - t * 0.1) * 2.0);
    float bands = fract(v * 4.0 + t * 0.2);
    ink_color = trip(v * 1.5 + r * 0.002 - t * 0.1);
    return vec2(smoothstep(0.1, 0.5, bands) * smoothstep(1.0, 0.6, bands) * 0.9 + 0.1, smoothstep(0.85, 1.0, v) * 0.3);`),

  fx('mandelbrot', 'Deep zoom', 'MANDELBROT', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 90 }, `
    float ph = mod(t * 0.35, 10.0);
    vec2 c = vec2(-0.743643887, 0.131825904) + p / (min(u_res.x, u_res.y) / u_dpr) * 3.0 * exp(-ph);
    vec2 z = vec2(0.0);
    float it = 0.0;
    for (int i = 0; i < 160; i++) {
      z = vec2(z.x * z.x - z.y * z.y, 2.0 * z.x * z.y) + c;
      if (dot(z, z) > 256.0) break;
      it += 1.0;
    }
    float sm = it - log2(max(log2(dot(z, z)), 1e-4)) + 4.0;
    float outside = step(it, 159.5);
    ink_color = trip(sm * 0.03 + t * 0.05);
    return vec2(outside * smoothstep(0.0, 0.15, sm / 160.0) * smoothstep(0.0, 0.5, ph) * smoothstep(10.0, 9.5, ph), 0.0);`),

  fx('julia', 'Julia', 'JULIA SET', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 90 }, `
    vec2 cc = 0.7885 * vec2(cos(t * 0.25), sin(t * 0.25));
    vec2 z = p / (min(u_res.x, u_res.y) / u_dpr) * 3.0 * (1.2 - u_density * 0.5);
    float it = 0.0;
    for (int i = 0; i < 96; i++) {
      z = vec2(z.x * z.x - z.y * z.y, 2.0 * z.x * z.y) + cc;
      if (dot(z, z) > 256.0) break;
      it += 1.0;
    }
    float sm = it - log2(max(log2(dot(z, z)), 1e-4)) + 4.0;
    ink_color = trip(sm * 0.05 + t * 0.1);
    return vec2(it > 95.5 ? 0.15 : sqrt(smoothstep(0.02, 0.4, sm / 96.0)), 0.0);`),

  fx('spiral', 'Hypno spiral', 'SPIRAL', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    float r = length(p) + 1.0;
    float s = atan(p.y, p.x) / 6.2832 * (3.0 + floor(u_chaos * 4.0)) + log(r) * 2.5 - t * 0.8;
    ink_color = trip(floor(s) * 0.13 + t * 0.05);
    return vec2(smoothstep(0.3, 0.7, 0.5 + 0.5 * sin(s * 6.2832)) * smoothstep(0.0, 40.0, r), 0.0);`),

  fx('warp', 'Domain warp', 'MARBLE', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    vec2 q = p * 0.004;
    vec2 w1 = vec2(fbm(q + vec2(0.0, t * 0.1)), fbm(q + vec2(5.2, 1.3)));
    vec2 w2 = vec2(fbm(q + 4.0 * w1 + vec2(1.7, 9.2) + t * 0.12), fbm(q + 4.0 * w1 + vec2(8.3, 2.8) - t * 0.1));
    float v = fbm(q + (3.0 + u_chaos * 2.0) * w2);
    ink_color = trip(v * 2.0 + length(w2) * 0.8 + t * 0.03);
    return vec2(0.25 + 0.75 * smoothstep(0.2, 0.9, v), smoothstep(0.8, 1.0, v) * 0.3);`),

  fx('oilfilm', 'Oil slick', 'THIN FILM', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 80 }, `
    vec2 q = p * 0.005;
    float th = fbm(q + vec2(t * 0.08, -t * 0.05)) + 0.5 * fbm(q * 3.0 - t * 0.1);
    float s = abs(sin(th * 9.0 + t));
    ink_color = trip(th * (3.0 + u_chaos * 3.0) + t * 0.05);
    return vec2((0.45 + 0.55 * pow(s, 0.6)) * 0.85, pow(s, 20.0) * 0.4);`),

  fx('rainbowmoire', 'Rainbow moiré', 'INTERFERENCE', { density: 55, size: 1.5, glow: 20, chaos: 40, opacity: 85 }, `
    vec2 a = p - vec2(sin(t * 0.4), cos(t * 0.3)) * 120.0;
    vec2 b = p + vec2(sin(t * 0.33), cos(t * 0.45)) * 120.0;
    float k = 6.2832 / (u_cell * 0.8);
    ink_color = trip((length(a) - length(b)) * 0.002 + t * 0.1);
    return vec2(smoothstep(0.0, 0.4 - u_chaos * 0.3, sin(length(a) * k) * sin(length(b) * k)), 0.0);`),

  fx('hypno', 'Hypno rings', 'RINGS', { density: 50, size: 1.5, glow: 20, chaos: 40, opacity: 85 }, `
    float s = length(p) / (u_cell * 1.5) - t * 1.5 + sin(atan(p.y, p.x) * 5.0 + t) * u_chaos * 0.5;
    ink_color = trip(floor(s) * 0.08 + t * 0.02);
    return vec2(smoothstep(0.35, 0.65, 0.5 + 0.5 * sin(s * 6.2832)), 0.0);`),

  fx('mandala', 'Mandala', 'ROSE CURVES', { density: 50, size: 1.6, glow: 45, chaos: 40, opacity: 90 }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.45;
    float r = length(p) / R0;
    float a = atan(p.y, p.x);
    float ink = 0.0;
    vec3 col = u_color;
    for (int i = 0; i < 5; i++) {
      float fi = float(i);
      float petals = 3.0 + fi * 2.0 + floor(u_chaos * 2.0);
      float rr = abs(cos(petals * 0.5 * (a + t * 0.2 * (mod(fi, 2.0) * 2.0 - 1.0)))) * (0.25 + fi * 0.17) * (0.9 + 0.1 * sin(t + fi));
      float d = abs(r - rr) * R0;
      float l = fill(d, u_radius * 0.5) + halo(d, u_radius * 0.5, 40.0) * 0.5;
      col = mix(col, trip(fi * 0.15 + t * 0.05), step(ink, l));
      ink = max(ink, l);
    }
    ink_color = col;
    return vec2(ink, 0.0);`),

  fx('truchet', 'Truchet flow', 'TILES', { density: 45, size: 1.6, glow: 20, chaos: 40, opacity: 90 }, `
    float c = u_cell * 2.0;
    vec2 id; vec2 q = cellOf(p, c, id) / c;
    if (hash(id) > 0.5) q.x = -q.x;
    vec2 q1 = q - vec2(0.5), q2 = q + vec2(0.5);
    float d1 = abs(length(q1) - 0.5), d2 = abs(length(q2) - 0.5);
    float ang = d1 < d2 ? atan(q1.y, q1.x) : atan(q2.y, q2.x);
    float flow = fract(ang / 1.5708 + t * 0.5 + (id.x + id.y) * 0.5);
    ink_color = trip((id.x + id.y) * 0.05 + flow * 0.3 + t * 0.05);
    return vec2(fill(min(d1, d2) * c, u_radius * 0.8 + c * 0.05) * (0.35 + 0.65 * smoothstep(0.5, 0.0, abs(flow - 0.5))), 0.0);`),

  fx('plasmarainbow', 'Acid plasma', 'PLASMA', { density: 50, size: 1.5, glow: 20, chaos: 40, opacity: 85 }, `
    vec2 q = p * 0.008;
    float v = sin(q.x + t) + sin(q.y * 1.3 - t * 0.8) + sin((q.x + q.y) * 0.7 + t * 1.3) + sin(length(q + vec2(sin(t * 0.3), cos(t * 0.4)) * 3.0) * 1.5 - t);
    ink_color = trip(v * 0.15 + t * 0.05);
    return vec2(0.55 + 0.45 * sin(v * 3.1416 * (1.0 + u_chaos)), 0.0);`),

  fx('melt', 'Melt', 'DRIP', { density: 50, size: 1.5, glow: 20, chaos: 50, opacity: 85 }, `
    float drip = sin(uv.x * 20.0 + t) * 0.03 + fbm(vec2(uv.x * 8.0, t * 0.3)) * 0.25 * (0.5 + u_chaos);
    float s = (uv.y - drip * uv.y) * (10.0 + u_density * 20.0) - t * 0.5;
    float band = fract(s);
    ink_color = trip(floor(s) * 0.1);
    return vec2(smoothstep(0.05, 0.15, band) * smoothstep(0.95, 0.8, band), 0.0);`),

  fx('breathing', 'Breathing walls', 'WARPED GRID', { density: 50, size: 1.5, glow: 20, chaos: 50, opacity: 85 }, `
    vec2 q = p + vec2(sin(p.y * 0.02 + t), cos(p.x * 0.02 + t * 0.8)) * 20.0 * (0.5 + u_chaos) * (0.5 + 0.5 * sin(t * 0.7));
    float c = u_cell * 1.5;
    vec2 g = (0.5 - abs(fract(q / c) - 0.5)) * c;
    ink_color = trip(dot(floor(q / c), vec2(0.07, 0.11)) + t * 0.05);
    return vec2(fill(min(g.x, g.y), u_radius * 0.4), 0.0);`),

  fx('flowerlife', 'Flower of life', 'SACRED GEOMETRY', { density: 45, size: 1.4, glow: 40, chaos: 30, opacity: 90 }, `
    float R = u_cell * 3.0;
    vec2 q = rot(t * 0.05) * p / R;
    mat2 B = mat2(1.0, 0.0, 0.5, 0.8660254);
    vec2 f0 = floor(inverse(B) * q);
    float best = 1e9;
    vec2 bestId = vec2(0.0);
    for (int j = -2; j <= 2; j++) for (int i = -2; i <= 2; i++) {
      vec2 L = f0 + vec2(float(i), float(j));
      float d = abs(length(q - B * L) - 1.0);
      if (d < best) { best = d; bestId = L; }
    }
    float pulse = 0.5 + 0.5 * sin(t * 1.5 - length(bestId) * 0.6);
    ink_color = trip(length(bestId) * 0.08 + t * 0.05);
    return vec2((fill(best * R, u_radius * 0.4) + halo(best * R, u_radius * 0.4, u_cell) * pulse) * (0.4 + 0.6 * pulse), 0.0);`),

  fx('checkertunnel', 'Checker tunnel', 'DEMO TUNNEL', { density: 50, size: 1.5, glow: 20, chaos: 40, opacity: 85 }, `
    float r = length(p) + 1.0;
    float z = 300.0 / r + t * 2.0;
    float u = atan(p.y, p.x) / 6.2832 * 16.0 + t * 0.3 * (1.0 + u_chaos);
    ink_color = trip(floor(z) * 0.07 + t * 0.03);
    return vec2((0.25 + 0.75 * mod(floor(z) + floor(u), 2.0)) * smoothstep(0.0, 120.0, r), 0.0);`),

  fx('droste', 'Droste', 'INFINITE ZOOM', { density: 50, size: 1.5, glow: 20, chaos: 40, opacity: 85 }, `
    vec2 q = p / (min(u_res.x, u_res.y) / u_dpr * 0.5);
    float s = log2(max(abs(q.x), abs(q.y)) + 1e-4);
    vec2 qr = rot(floor((s + fract(t * 0.25)) * 2.0) * 0.15 * (1.0 + u_chaos) + t * 0.1) * q;
    float sq = log2(max(abs(qr.x), abs(qr.y)) + 1e-4) + fract(t * 0.25);
    float f = fract(sq * 2.0);
    ink_color = trip(floor(sq * 2.0) * 0.11);
    return vec2(smoothstep(0.0, 0.08, f) * smoothstep(0.35, 0.2, f) * smoothstep(-6.0, -4.0, s), 0.0);`),

  fx('chromatic', 'Chromatic waves', 'RGB SPLIT', { density: 50, size: 1.6, glow: 40, chaos: 40, opacity: 90 }, `
    vec3 col = vec3(0.0);
    for (int i = 0; i < 3; i++) {
      float ph = float(i) * (0.6 + u_chaos);
      float ch = 0.0;
      for (int k = 0; k < 3; k++) {
        float fk = float(k);
        float y = 0.3 + fk * 0.2 + 0.12 * sin(uv.x * 6.0 + t * 1.2 + ph + fk) + 0.05 * sin(uv.x * 17.0 - t * 1.7 + ph);
        float d = abs(uv.y - y) * u_res.y / u_dpr;
        ch = max(ch, fill(d, u_radius * 1.2) + halo(d, u_radius * 1.2, 120.0) * 0.6);
      }
      col[i] = ch;
    }
    float m = max(max(col.r, col.g), col.b);
    ink_color = col / max(m, 1e-3);
    return vec2(m, 0.0);`),

  fx('stainedglass', 'Stained glass', 'LEADED GLASS', { density: 45, size: 1.6, glow: 20, chaos: 35, opacity: 85 }, `
    vec2 q = p / (u_cell * 4.0);
    vec2 ip = floor(q), fp = fract(q);
    float d1 = 8.0, d2 = 8.0;
    vec2 best = vec2(0.0);
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
      vec2 o = vec2(float(x), float(y));
      vec2 r = o + 0.5 + 0.45 * sin(t * (0.3 + u_chaos * 0.5) + 6.2832 * hash2(ip + o)) - fp;
      float d = dot(r, r);
      if (d < d1) { d2 = d1; d1 = d; best = ip + o; } else if (d < d2) { d2 = d; }
    }
    float h = hash(best);
    float glass = smoothstep(u_radius * 0.6, u_radius * 0.6 + 1.5, (sqrt(d2) - sqrt(d1)) * u_cell * 2.0);
    ink_color = trip(h + t * 0.03);
    return vec2(glass * (0.45 + 0.35 * h) * (0.7 + 0.3 * sin(t * 1.2 + h * 6.2832)), 0.0);`),

  fx('stargate', 'Stargate', 'SLIT SCAN', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 90 }, `
    float y = uv.y - 0.5;
    float ay = abs(y) + 0.002;
    float z = 0.12 / ay;
    float x = (uv.x - 0.5) * z * 3.0;
    float s = z + t * 3.0;
    float stripes = fbm(vec2(x * 2.0, s * 0.5) + u_chaos * fbm(vec2(x, s * 0.2)));
    float band = smoothstep(0.4, 0.7, stripes) * smoothstep(0.0, 0.15, ay);
    ink_color = trip(x * 0.1 + s * 0.05 + sign(y) * 0.25);
    return vec2(band, band * step(0.95, stripes) * 0.3);`),

  fx('opart', 'Op art', 'RILEY WAVES', { density: 50, size: 1.5, glow: 0, chaos: 50, opacity: 90, color: '#e7dfce' }, `
    float w = sin(p.y * 0.01 + t) * 30.0 * (0.5 + u_chaos) + sin(p.y * 0.023 - t * 0.7) * 15.0;
    float pitch = u_cell * 0.6;
    float s = (p.x + w) / pitch;
    ink_color = trip(sin(p.y * 0.003 + t * 0.2) * 0.3);
    return vec2(fill((abs(fract(s) - 0.5) - 0.25) * pitch, 0.0), 0.0);`),

  // Gradients
  fx('silk', 'Silk', 'FOLDS', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 80 }, `
    vec2 q = p * 0.004;
    for (int i = 0; i < 4; i++) {
      float fi = float(i);
      q += 0.35 * vec2(sin(q.y * 1.7 + t * 0.3 + fi), cos(q.x * 1.3 - t * 0.25 + fi * 1.7));
    }
    float v = 0.5 + 0.5 * sin(q.x * 2.0 + q.y * 1.5);
    ink_color = shade(q.y * 0.04);
    return vec2(0.15 + 0.75 * v + deband(), pow(v, 3.0 + u_chaos * 4.0) * 0.45);`),

  fx('nebula', 'Nebula', 'DEEP SKY', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    vec2 q = p * 0.003 + vec2(t * 0.02, 0.0);
    float n = fbm(q + fbm(q * 1.7 - t * 0.03) * (0.8 + u_chaos));
    vec2 sid = floor(p / 1.5);
    float stars = step(0.997, hash(sid)) * (0.5 + 0.5 * sin(t * 3.0 + hash(sid + 1.0) * 40.0));
    ink_color = shade(n * 0.25 - 0.1);
    return vec2(smoothstep(0.35, 0.85, n) * 0.85 + stars + deband(), stars + smoothstep(0.8, 1.0, n) * 0.25);`),

  fx('sunrise', 'Sunrise', 'HORIZON', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85, color: '#ed8a51' }, `
    float ph = 0.5 + 0.5 * sin(t * 0.25);
    float hy = 0.72;
    float above = step(uv.y, hy);
    float d = length((uv - vec2(0.5, mix(0.85, 0.45, ph))) * vec2(aspect(), 1.0));
    float sky = mix(0.15, 0.6, uv.y / hy) * (0.4 + 0.6 * ph);
    float sun = (fill(d * u_res.y / u_dpr, min(u_res.x, u_res.y) / u_dpr * 0.08) + 0.4 * exp(-d * 5.0)) * above;
    float refl = (1.0 - above) * exp(-pow((uv.x - 0.5) * aspect() * 6.0, 2.0)) * (0.5 + 0.5 * sin(uv.y * 200.0 + t * 3.0)) * 0.5 * ph;
    ink_color = shade((1.0 - uv.y) * 0.08);
    return vec2(max(sky * above + sun, refl + (1.0 - above) * 0.12) + deband(), sun * 0.5);`),

  fx('holo', 'Holographic', 'FOIL', { density: 50, size: 1.5, glow: 30, chaos: 30, opacity: 80 }, `
    float n = fbm(p * 0.006 + t * 0.05);
    float x = dot(uv - 0.5, vec2(cos(t * 0.3), sin(t * 0.3))) * 2.0 + n * 1.5;
    float v = 0.55 + 0.45 * sin(x * 6.2832 * (1.0 + u_chaos));
    ink_color = trip(x);
    return vec2(v * 0.8 + deband(), pow(v, 8.0) * 0.4);`),

  fx('chrome', 'Liquid chrome', 'METAL', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85, color: '#e7dfce' }, `
    float h = fbm(p * 0.0035 + vec2(t * 0.06, -t * 0.04)) * 3.0 + uv.y * 2.0;
    float v = pow(0.5 + 0.5 * sin(h * 3.1416 * (1.5 + u_chaos)), 1.5);
    ink_color = shade(v * 0.05);
    return vec2(0.1 + 0.8 * v + deband(), smoothstep(0.85, 1.0, v) * 0.6);`),

  fx('orbs', 'Orbs', 'SOFT CIRCLES', { density: 50, size: 1.5, glow: 30, chaos: 50, opacity: 85 }, `
    vec2 a = vec2(aspect(), 1.0);
    float l = 0.0;
    for (int i = 0; i < 7; i++) {
      float fi = float(i);
      vec2 c = vec2(a.x * (0.5 + 0.48 * sin(t * (0.11 + 0.03 * fi) + fi * 2.4)), 0.5 + 0.48 * cos(t * (0.09 + 0.025 * fi) + fi * 1.1));
      float r = 0.12 + 0.12 * hash1(fi);
      float d = length(uv * a - c);
      l = 1.0 - (1.0 - l) * (1.0 - smoothstep(r, r * (0.2 + u_chaos * 0.5), d) * (0.25 + 0.3 * hash1(fi + 5.0)));
    }
    ink_color = shade(l * 0.08);
    return vec2(l + deband(), 0.0);`),

  fx('vapor', 'Vapor', 'DUOTONE', { density: 50, size: 1.5, glow: 20, chaos: 40, opacity: 80 }, `
    float g = smoothstep(0.0, 1.0, uv.y + 0.1 * sin(uv.x * 3.0 + t * 0.4));
    ink_color = mix(u_color, clamp(hueShift(u_color, 2.0 + u_chaos), 0.0, 1.0), g);
    float bands = step(0.5, fract(uv.y * 40.0 - t * 0.5)) * smoothstep(0.5, 1.0, uv.y) * 0.25;
    return vec2(0.35 + 0.45 * (1.0 - uv.y) - bands + deband(), 0.0);`),

  fx('burst', 'Sunburst', 'RAYS', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 80, color: '#ed8a51' }, `
    float rays = smoothstep(0.2, 0.8, 0.5 + 0.5 * sin((atan(p.y, p.x) + t * 0.1) * (12.0 + floor(u_chaos * 12.0))));
    float r = length(p) / (length(u_res) / u_dpr * 0.5);
    ink_color = shade(r * 0.1);
    return vec2((0.25 + 0.75 * rays) * exp(-r * 2.0) + 0.4 * exp(-r * r * 30.0) + deband(), exp(-r * r * 40.0) * 0.5);`),

  fx('dunes', 'Dunes', 'LAYERS', { density: 50, size: 1.5, glow: 20, chaos: 30, opacity: 85 }, `
    float ink = 0.0;
    vec3 col = u_color;
    for (int i = 0; i < 5; i++) {
      float fi = float(i);
      float y0 = 0.35 + fi * 0.12 + 0.06 * sin(uv.x * (3.0 + fi) + t * (0.2 + fi * 0.1) + fi) + 0.03 * sin(uv.x * 11.0 - t * 0.3 + fi);
      float layer = smoothstep(y0, y0 + 0.003 + u_chaos * 0.02, uv.y);
      col = mix(col, shade(fi * 0.03), layer);
      ink = mix(ink, 0.2 + fi * 0.17, layer);
    }
    ink_color = col;
    return vec2(ink + 0.15 * (1.0 - uv.y) + deband(), 0.0);`),

  fx('ribbon', 'Ribbon', 'SOFT CURVE', { density: 50, size: 1.5, glow: 40, chaos: 40, opacity: 85 }, `
    float y = 0.5 + 0.2 * sin(uv.x * 4.0 + t * 0.7) + 0.1 * sin(uv.x * 9.0 - t * 1.1) * (0.5 + u_chaos);
    float dy = (uv.y - y) * u_res.y / u_dpr;
    float w = 30.0 + 20.0 * sin(uv.x * 3.0 + t);
    float core = exp(-dy * dy / (w * w));
    ink_color = shade(uv.x * 0.15 + dy * 0.002);
    return vec2(core * 0.8 + exp(-pow(abs(dy) - w * 0.7, 2.0) / 40.0) * 0.4 + deband(), pow(core, 4.0) * 0.4);`),

  fx('fog', 'Fog', 'DEPTH HAZE', { density: 50, size: 1.5, glow: 20, chaos: 40, opacity: 75, color: '#e7dfce' }, `
    float ink = 0.0;
    for (int i = 0; i < 4; i++) {
      float fi = float(i);
      float f = fbm(vec2(uv.x * aspect() * (1.5 + fi) + t * (0.05 + 0.04 * fi) * (1.0 + u_chaos), uv.y * 3.0 + fi * 7.0));
      ink = max(ink, smoothstep(0.4, 0.8, f) * smoothstep(0.2 + fi * 0.15, 0.9, uv.y + 0.1 * fi) * (0.35 + fi * 0.12));
    }
    return vec2(ink + deband(), 0.0);`),

  fx('haze', 'Heat haze', 'SHIMMER', { density: 50, size: 1.5, glow: 20, chaos: 40, opacity: 80, color: '#ed8a51' }, `
    vec2 q = uv + vec2(sin(uv.y * 60.0 + t * 4.0) * 0.003 * (0.5 + u_chaos), 0.0);
    float bands = 0.5 + 0.5 * sin(q.y * 12.0 - t * 0.6 + fbm(q * 4.0 + t * 0.2) * 3.0);
    ink_color = shade(q.y * 0.12);
    return vec2(smoothstep(1.0, 0.0, q.y) * (0.4 + 0.5 * bands) + deband(), 0.0);`),

  fx('eclipse', 'Eclipse', 'CORONA', { density: 50, size: 1.5, glow: 40, chaos: 50, opacity: 90, color: '#e7dfce' }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.22 * (1.0 + 0.05 * sin(t));
    float r = length(p);
    float corona = exp(-max(r - R0, 0.0) / (R0 * (0.25 + 0.2 * fbm(vec2(atan(p.y, p.x) * 3.0, t * 0.3)) * (1.0 + u_chaos))));
    float outside = 1.0 - fill(r, R0);
    ink_color = shade((r - R0) / R0 * 0.1);
    return vec2(corona * outside + deband(), exp(-pow((r - R0) / 3.0, 2.0)) * 0.7 * outside);`),

  fx('prism', 'Prism', 'DISPERSION', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 90 }, `
    vec2 a = vec2(aspect(), 1.0);
    vec2 v = uv * a - vec2(a.x * 0.42, 0.5 + 0.05 * sin(t * 0.3));
    float ang = atan(v.y, v.x);
    float spread = 0.22 + 0.08 * sin(t * 0.4) + u_chaos * 0.15;
    float fan = smoothstep(spread, spread * 0.85, abs(ang)) * step(0.0, v.x) * exp(-length(v) * 0.6);
    float beam = exp(-pow(v.y / 0.006, 2.0)) * step(v.x, 0.0);
    ink_color = mix(trip(ang / spread * 0.4), vec3(1.0), step(v.x, 0.0));
    return vec2(fan * 0.85 + beam + deband(), beam * 0.5);`),

  fx('topoglow', 'Posterized', 'TONE STEPS', { density: 50, size: 1.5, glow: 20, chaos: 40, opacity: 85 }, `
    float k = fbm(p * 0.003 + vec2(t * 0.04, t * 0.02)) * (6.0 + floor(u_chaos * 8.0));
    float v = (floor(k) + smoothstep(0.85, 1.0, fract(k))) / (6.0 + floor(u_chaos * 8.0));
    ink_color = shade(v * 0.15);
    return vec2(v * 0.9 + deband(), 0.0);`),

  fx('breath', 'Breath', 'LINEAR SHIFT', { density: 50, size: 1.5, glow: 20, chaos: 40, opacity: 80 }, `
    float g = clamp(dot(uv - 0.5, vec2(cos(t * 0.1), sin(t * 0.1))) + 0.5, 0.0, 1.0);
    ink_color = mix(u_color, clamp(hueShift(u_color, 1.2 + u_chaos), 0.0, 1.0), g);
    return vec2(0.3 + 0.5 * mix(g, 1.0 - g, 0.5 + 0.5 * sin(t * 0.6)) + deband(), 0.0);`),

  fx('corners', 'Corner glow', 'EDGE LIGHT', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    vec2 a = vec2(aspect(), 1.0);
    float l = 0.0;
    for (int i = 0; i < 4; i++) {
      float ang = t * 0.4 + float(i) * 1.5708;
      vec2 c = clamp(vec2(0.5) + vec2(cos(ang), sin(ang)) * 0.7071, 0.0, 1.0);
      vec2 d = (uv - c) * a;
      l += exp(-dot(d, d) * (3.0 + u_chaos * 4.0)) * (0.35 + 0.25 * sin(t + float(i)));
    }
    ink_color = shade(l * 0.1);
    return vec2(clamp(l, 0.0, 1.0) + deband(), 0.0);`),

  fx('riso', 'Riso', 'STOCHASTIC', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 90 }, `
    vec2 a = vec2(aspect(), 1.0);
    float num = 0.0, den = 0.0;
    for (int i = 0; i < 4; i++) {
      float fi = float(i);
      vec2 c = vec2(a.x * (0.5 + 0.45 * sin(t * (0.3 + 0.07 * fi) + fi * 1.9)), 0.5 + 0.45 * cos(t * (0.25 + 0.06 * fi) + fi * 2.7));
      float w = 1.0 / (0.02 + dot(uv * a - c, uv * a - c) * 4.0);
      num += w * hash1(fi + 3.0);
      den += w;
    }
    float v = smoothstep(0.1, 0.9, num / den);
    ink_color = shade(v * 0.1);
    return vec2(step(hash(floor(p / max(u_radius * 0.8, 1.0)) + floor(t * 8.0) * u_chaos), v) * 0.9, 0.0);`),

  fx('smoke', 'Smoke', 'WISPS', { density: 50, size: 1.5, glow: 20, chaos: 50, opacity: 80, color: '#e7dfce' }, `
    vec2 q = vec2(p.x * 0.004, p.y * 0.003 + t * 0.15);
    q.x += fbm(q * 1.3 + t * 0.05) * 1.2 * (0.6 + u_chaos);
    return vec2(smoothstep(0.45, 0.8, fbm(q * vec2(1.0, 2.0))) * (0.4 + 0.6 * uv.y) + deband(), 0.0);`),

  fx('flare', 'Lens flare', 'GHOSTS', { density: 50, size: 1.5, glow: 40, chaos: 40, opacity: 90 }, `
    vec2 a = vec2(aspect(), 1.0);
    vec2 L = vec2(0.5 + 0.35 * sin(t * 0.3), 0.35 + 0.15 * cos(t * 0.23));
    vec2 v = (uv - L) * a;
    float core = exp(-dot(v, v) * 300.0) + 0.3 * exp(-length(v) * 8.0);
    float streak = exp(-abs(v.y) * 300.0) * exp(-abs(v.x) * 2.0) * 0.6;
    vec3 col = vec3(core + streak);
    float total = core + streak;
    vec2 axis = (vec2(0.5) - L) * a;
    for (int i = 1; i <= 4; i++) {
      float fi = float(i);
      float r = 0.02 + 0.025 * fi * (0.5 + u_chaos);
      float gh = smoothstep(r * 0.15, -r * 0.15, sdHex(v - axis * (fi * 0.55), r)) * 0.15;
      col += trip(fi * 0.17) * gh;
      total += gh;
    }
    ink_color = col / max(total, 1e-3);
    return vec2(total + deband(), core * 0.6);`),

  fx('goldenhour', 'Golden hour', 'DUST', { density: 50, size: 1.5, glow: 40, chaos: 40, opacity: 85, color: '#ed8a51' }, `
    float d = length((uv - vec2(1.1, 0.2)) * vec2(aspect(), 1.0));
    float light = exp(-d * 1.6) * 0.8;
    float motes = 0.0;
    for (int i = 0; i < 2; i++) {
      float fi = float(i);
      vec2 q = p / (30.0 + fi * 25.0) + vec2(t * 0.1 * (1.0 + fi), sin(t * 0.3 + fi) * 0.5);
      vec2 id = floor(q);
      vec2 f = fract(q) - 0.5 - (hash2(id + fi) - 0.5) * 0.6;
      motes += step(0.85 - u_chaos * 0.1, hash(id + fi * 9.0)) * exp(-dot(f, f) * 80.0) * (0.5 + 0.5 * sin(t * 2.0 + hash(id) * 30.0));
    }
    ink_color = shade(d * 0.06);
    return vec2(light + motes * light * 1.5 + deband(), motes * 0.4);`),

  fx('pool', 'Pool light', 'SOFT CAUSTICS', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 80, color: '#91b5ae' }, `
    vec2 q = p * 0.006 - 250.0;
    vec2 i = q;
    float c = 1.0;
    for (int n = 0; n < 4; n++) {
      float tn = t * 0.5 * (1.0 - 3.5 / float(n + 1));
      i = q + vec2(cos(tn - i.x) + sin(tn + i.y), sin(tn - i.y) + cos(tn + i.x));
      c += 1.0 / length(vec2(q.x / (sin(i.x + tn) / 0.005), q.y / (cos(i.y + tn) / 0.005)));
    }
    float v = clamp(pow(abs(1.17 - pow(c / 4.0, 1.4)), 6.0 - u_chaos * 3.0), 0.0, 1.0);
    ink_color = shade(v * 0.08);
    return vec2(v * 0.9 + 0.1 + deband(), step(0.85, v) * 0.3);`),

  fx('shine', 'Shine', 'GLOSS SWEEP', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 80 }, `
    float g = dot(uv, vec2(0.7, 0.5));
    float band = exp(-pow((g - (fract(t * 0.15) * 2.0 - 0.3)) * (12.0 - u_chaos * 6.0), 2.0));
    ink_color = shade(g * 0.1);
    return vec2(0.25 + 0.2 * (1.0 - uv.y) + band * 0.7 + deband(), band * 0.5);`),

  fx('glowripple', 'Glow rings', 'SOFT RIPPLES', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    float l = 0.0;
    for (int i = 0; i < 3; i++) {
      float fi = float(i);
      float period = 4.0 + fi;
      float tt = (t + fi * 1.7) / period;
      vec2 c = (vec2(hash1(fi + floor(tt) * 3.0), hash1(fi + floor(tt) * 7.0 + 1.0)) - 0.5) * u_res / u_dpr * 0.8;
      float d = length(p - c) - fract(tt) * 500.0;
      l += exp(-d * d / (2000.0 + u_chaos * 6000.0)) * (1.0 - fract(tt));
    }
    ink_color = shade(l * 0.1);
    return vec2(clamp(l, 0.0, 1.0) * 0.85 + deband(), 0.0);`),

  fx('blinds', 'Blinds', 'WINDOW LIGHT', { density: 50, size: 1.5, glow: 20, chaos: 40, opacity: 85, color: '#ed8a51' }, `
    vec2 q = rot(-0.35) * p;
    float pitch = 26.0 + u_cell;
    float soft = 0.08 + u_chaos * 0.12;
    float lit = smoothstep(0.32 + soft, 0.32 - soft, abs(fract((q.y + t * 6.0) / pitch) - 0.5) * 2.0);
    float win = smoothstep(0.5, 0.35, abs(uv.x - 0.55 - 0.05 * sin(t * 0.2))) * smoothstep(0.55, 0.35, abs(uv.y - 0.5));
    ink_color = shade(uv.x * 0.05);
    return vec2(lit * win * (0.75 + 0.25 * fbm(p * 0.01 + t * 0.2)) * 0.85 + 0.08 + deband(), 0.0);`),

  // Dither
  fx('noisedither', 'Noise dither', 'WHITE NOISE', { density: 60, size: 2, glow: 0, chaos: 50, opacity: 85 }, `
    float c = max(u_cell * 0.25, 2.0);
    vec2 id; vec2 q = cellOf(p, c, id);
    float on = step(hash(id + floor(t * 10.0) * u_chaos), tone(p, uv, t));
    return vec2(on * fill(max(abs(q.x), abs(q.y)), c * 0.5 * clamp(u_radius / 2.0, 0.4, 1.0)), 0.0);`),

  fx('wavescreen', 'Wave screen', 'LINE SCREEN', { density: 55, size: 1.6, glow: 0, chaos: 50, opacity: 85 }, `
    float pitch = u_cell * 0.5;
    float y = p.y + sin(p.x * 0.03 + t) * pitch * (0.5 + u_chaos);
    return vec2(fill(abs((fract(y / pitch) - 0.5) * pitch), pitch * 0.5 * tone(p, uv, t)), 0.0);`),

  fx('diamond', 'Diamond screen', 'AM SCREEN', { density: 55, size: 2, glow: 0, chaos: 30, opacity: 85 }, `
    float c = u_cell * 0.7;
    vec2 id; vec2 q = cellOf(rot(0.7854) * p, c, id);
    return vec2(fill(abs(q.x) + abs(q.y), c * 0.7 * tone(p, uv, t)), 0.0);`),

  fx('plusscreen', 'Plus screen', 'CROSS DITHER', { density: 55, size: 2, glow: 0, chaos: 30, opacity: 85 }, `
    float c = u_cell * 0.6;
    vec2 id; vec2 q = cellOf(p, c, id);
    float v = tone((id + 0.5) * c, uv, t);
    float a = c * 0.45 * v, w = max(c * 0.12 * v, 0.4);
    return vec2(max(fill(abs(q.x), w) * fill(abs(q.y), a), fill(abs(q.y), w) * fill(abs(q.x), a)), 0.0);`),

  fx('ringscreen', 'Ring screen', 'CONCENTRIC', { density: 55, size: 1.6, glow: 0, chaos: 30, opacity: 85 }, `
    float pitch = u_cell * 0.5;
    float r = length(p - vec2(sin(t * 0.3), cos(t * 0.2)) * 80.0);
    return vec2(fill(abs((fract(r / pitch) - 0.5) * pitch), pitch * 0.5 * tone(p, uv, t)), 0.0);`),

  fx('spiralscreen', 'Spiral screen', 'SPIRAL LINE', { density: 55, size: 1.6, glow: 0, chaos: 30, opacity: 85 }, `
    float pitch = u_cell * 0.5;
    float s = length(p) / pitch - atan(p.y, p.x) / 6.2832 * (1.0 + floor(u_chaos * 3.0)) + t * 0.5;
    return vec2(fill(abs((fract(s) - 0.5) * pitch), pitch * 0.5 * tone(p, uv, t)), 0.0);`),

  fx('bayersweep', 'Bayer sweep', 'ORDERED DITHER', { density: 55, size: 2, glow: 0, chaos: 30, opacity: 85 }, `
    float c = u_cell * 0.35;
    vec2 id; vec2 q = cellOf(p, c, id);
    float g = abs(fract(dot(uv, vec2(0.6, 0.4)) * (1.0 + u_chaos) - t * 0.1) * 2.0 - 1.0);
    return vec2(step(bayer8(id), g) * fill(max(abs(q.x), abs(q.y)), c * 0.46), 0.0);`),

  fx('ditherblobs', 'Dither blobs', 'BAYER BLOBS', { density: 55, size: 2, glow: 0, chaos: 40, opacity: 85 }, `
    vec2 a = vec2(aspect(), 1.0);
    float f = 0.0;
    for (int i = 0; i < 5; i++) {
      float fi = float(i);
      vec2 c = vec2(a.x * (0.5 + 0.4 * sin(t * (0.5 + 0.13 * fi) + fi * 2.3)), 0.5 + 0.38 * cos(t * (0.43 + 0.11 * fi) + fi * 1.7));
      float r = 0.12 + 0.05 * sin(t + fi);
      f += r * r / max(dot(uv * a - c, uv * a - c), 1e-5);
    }
    float c = u_cell * 0.35;
    vec2 id; vec2 q = cellOf(p, c, id);
    return vec2(step(bayer(id), smoothstep(0.3, 2.0 + u_chaos, f)) * fill(max(abs(q.x), abs(q.y)), c * 0.46), 0.0);`),

  fx('ascii', 'ASCII', 'GLYPH RAMP', { density: 50, size: 2, glow: 0, chaos: 30, opacity: 90 }, `
    // Hex glyphs ordered by lit pixels: blank, 7, 1, 4, F, 2, E, 0, 8.
    const int RAMP[8] = int[8](7, 1, 4, 15, 2, 14, 0, 8);
    float gp = max(1.0, u_cell * 0.12 * u_radius / 2.0);
    vec2 g = floor(p / gp);
    vec2 cid = floor(g / vec2(4.0, 6.0));
    float lvl = floor(tone((cid + 0.5) * vec2(4.0, 6.0) * gp, uv, t) * 8.99);
    float on = lvl < 0.5 ? 0.0 : glyph(RAMP[int(lvl) - 1], vec2(mod(g.x, 4.0), mod(g.y, 6.0)));
    return vec2(on * (0.5 + 0.5 * lvl / 8.0), 0.0);`),

  // Pixel art
  fx('hearts', 'Hearts', 'SPRITES', { density: 50, size: 1.5, glow: 0, chaos: 30, opacity: 90 }, `
    const int HEART[6] = int[6](54, 127, 127, 62, 28, 8);
    vec2 centre, local;
    vec2 g = pixelGrid(uv, max(2.0, u_cell * 0.2 * u_radius / 1.5), centre, local);
    vec2 sid = floor(g / vec2(9.0, 8.0));
    vec2 sp = mod(g, vec2(9.0, 8.0)) - 1.0;
    float inside = step(0.0, sp.x) * step(sp.x, 6.0) * step(0.0, sp.y) * step(sp.y, 5.0);
    float bit = inside > 0.5 ? float((HEART[int(sp.y)] >> (6 - int(sp.x))) & 1) : 0.0;
    float beat = pow(0.5 + 0.5 * sin(t * 3.0 + hash(sid) * 6.2832), 4.0);
    return vec2(bit * pixelSq(local) * (0.35 + 0.65 * beat) * step(u_chaos * 0.4, hash(sid + 1.0)), bit * beat * 0.2);`),

  fx('blocks', 'Blocks', 'TETROMINO', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 90 }, `
    const int SHAPES[6] = int[6](240, 102, 228, 232, 108, 198);
    vec2 centre, local;
    float gp = max(2.0, u_cell * 0.25 * u_radius / 1.5);
    vec2 g = pixelGrid(uv, gp, centre, local);
    vec2 cells = u_res / (gp * u_dpr * u_scale);
    float lane = floor(g.x / 5.0), lx = mod(g.x, 5.0);
    float h = hash(vec2(lane, 3.0));
    float cyc = t * (0.5 + h) * 6.0 + h * 50.0;
    float span = floor(cells.y) + 4.0;
    float row = g.y - floor(mod(cyc, span) - 2.0);
    int shape = SHAPES[int(hash(vec2(lane, floor(cyc / span))) * 5.99)];
    float bit = (lx < 4.0 && row >= 0.0 && row < 2.0) ? float((shape >> int((1.0 - row) * 4.0 + (3.0 - lx))) & 1) : 0.0;
    float gy = floor(cells.y) - 1.0 - g.y;
    float stack = step(gy, 1.0 + floor(hash(vec2(g.x, 9.0)) * 3.0 * u_chaos)) * step(0.3, hash(g + 0.5));
    return vec2(max(bit * (0.6 + 0.4 * h), stack * 0.45) * pixelSq(local), 0.0);`),

  fx('pixelsky', 'Pixel sky', 'PIXEL CLOUDS', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 85, color: '#e7dfce' }, `
    vec2 centre, local;
    float gp = max(2.0, u_cell * 0.2 * u_radius / 1.5);
    vec2 g = pixelGrid(uv, gp, centre, local);
    vec2 cells = u_res / (gp * u_dpr * u_scale);
    float c = fbm(vec2((g.x + floor(t * 4.0)) * 0.06, g.y * 0.12));
    float cloud = step(0.58 - u_chaos * 0.08, c) * step(g.y, cells.y * 0.65);
    float sun = step(length(g - vec2(cells.x * 0.8, cells.y * 0.22)), cells.y * 0.08);
    float hill = step(cells.y - 3.0 - floor(2.0 * sin(g.x * 0.1 + 1.0) + 2.0), g.y);
    return vec2(max(max(cloud * (0.45 + 0.35 * step(0.64, c)), sun), hill * 0.35) * pixelSq(local), sun * 0.3);`),

  fx('chomp', 'Chomp', 'ARCADE', { density: 50, size: 1.5, glow: 0, chaos: 30, opacity: 90, color: '#ed8a51' }, `
    vec2 centre, local;
    float gp = max(3.0, u_cell * 0.3 * u_radius / 1.5);
    vec2 g = pixelGrid(uv, gp, centre, local);
    vec2 cells = u_res / (gp * u_dpr * u_scale);
    float band = floor(g.y / 12.0);
    float lane = band * 12.0 + 6.0;
    float h = hash(vec2(band, 4.0));
    float x = floor(mod(t * 6.0 * (0.7 + h) * (1.0 + u_chaos) + h * 100.0, cells.x + 20.0) - 6.0);
    vec2 d = g - vec2(x, lane);
    float mouth = mod(floor(t * 8.0), 2.0) < 1.0 ? step(abs(d.y), d.x * 0.9 + 0.5) * step(0.0, d.x) : 0.0;
    float pac = step(length(d), 3.2) * (1.0 - mouth);
    float dots = step(mod(g.x, 4.0), 0.5) * step(abs(g.y - lane), 0.5) * step(x + 3.0, g.x);
    vec2 gd = g - vec2(x - 10.0, lane);
    float ghost = step(abs(gd.x), 3.0) * step(abs(gd.y), 3.0) * (gd.y < -1.0 ? step(length(gd + vec2(0.0, 1.0)), 3.2) : 1.0) * (gd.y > 2.0 ? step(0.5, mod(gd.x + floor(t * 8.0), 2.0)) : 1.0);
    float eyes = step(abs(abs(gd.x) - 1.5), 0.6) * step(abs(gd.y + 1.0), 0.6);
    float sq = pixelSq(local);
    return vec2(max(max(pac, dots * 0.7), ghost * 0.6 * (1.0 - eyes)) * sq, pac * 0.3 * sq);`),

  fx('sierpinski', 'Rule 90', 'AUTOMATON', { density: 50, size: 1.5, glow: 0, chaos: 30, opacity: 90 }, `
    vec2 centre, local;
    vec2 g = pixelGrid(uv, max(2.0, u_cell * 0.15 * u_radius / 1.5), centre, local);
    float n = mod(g.y + floor(t * 6.0), 64.0);
    float j = mod(g.x, 128.0) - 64.0;
    float on = 0.0;
    if (abs(j) <= n && mod(j + n, 2.0) < 0.5) {
      int N = int(n), K = int((j + n) * 0.5);
      on = float((K & (N - K)) == 0);
    }
    return vec2(on * pixelSq(local) * (0.35 + 0.65 * n / 64.0), 0.0);`),

  fx('pixelrain', 'Pixel rain', 'PIXEL WEATHER', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 85, color: '#91b5ae' }, `
    vec2 centre, local;
    float gp = max(2.0, u_cell * 0.15 * u_radius / 1.5);
    vec2 g = pixelGrid(uv, gp, centre, local);
    vec2 cells = u_res / (gp * u_dpr * u_scale);
    float h = hash(vec2(g.x, 1.0));
    float y = floor(mod(t * (10.0 + h * 15.0) * (1.0 + u_chaos) + h * 100.0, floor(cells.y) + 20.0));
    float drop = step(g.y, y) * step(y - 2.0, g.y) * step(0.8 - u_density * 0.3, h);
    float ground = step(floor(cells.y) - 1.0, g.y) * (0.3 + 0.3 * step(0.5, hash(g + floor(t * 6.0))));
    return vec2(max(drop, ground) * pixelSq(local), 0.0);`),

  fx('pixelwarp', 'Pixel warp', 'PIXEL STARS', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 90, color: '#e7dfce' }, `
    vec2 centre, local;
    float gp = max(2.0, u_cell * 0.15 * u_radius / 1.5);
    vec2 g = pixelGrid(uv, gp, centre, local);
    vec2 c = floor(u_res / (gp * u_dpr * u_scale) * 0.5);
    vec2 d = g - c;
    float ray = floor(atan(d.y, d.x) / 6.2832 * 64.0);
    float h = hash(vec2(ray, 2.0));
    float z = fract(h + t * (0.3 + h * 0.6) * (1.0 + u_chaos));
    float on = step(abs(length(d) - z * z * length(c)), 0.5 + z * 2.0) * step(0.6, hash(vec2(ray, 7.0)));
    return vec2(on * (0.3 + 0.7 * z) * pixelSq(local), step(0.85, z) * on * 0.3);`),

  fx('loading8', '8-bit loading', 'PROGRESS', { density: 50, size: 1.5, glow: 0, chaos: 30, opacity: 90 }, `
    vec2 centre, local;
    float gp = max(3.0, u_cell * 0.25 * u_radius / 1.5);
    vec2 g = pixelGrid(uv, gp, centre, local);
    vec2 cells = floor(u_res / (gp * u_dpr * u_scale));
    float rowY = floor(cells.y * 0.5);
    float w = floor(cells.x * 0.6), x0 = floor((cells.x - w) * 0.5);
    float prog = fract(t * 0.12 * (1.0 + u_chaos));
    float inBar = step(x0, g.x) * step(g.x, x0 + w) * step(abs(g.y - rowY), 1.5);
    float frame = step(abs(g.y - rowY), 2.5) * step(x0 - 1.0, g.x) * step(g.x, x0 + w + 1.0) * (1.0 - inBar);
    float filled = inBar * step(g.x - x0, prog * w) * step(0.5, mod(g.x - x0, 3.0));
    int pct = int(prog * 99.0);
    float mid = floor(x0 + w * 0.5);
    float digits = glyph(pct / 10, g - vec2(mid - 4.0, rowY - 8.0)) + glyph(int(mod(float(pct), 10.0)), g - vec2(mid, rowY - 8.0));
    return vec2(max(max(frame * 0.6, filled), digits) * pixelSq(local), filled * step(prog * w - 3.0, g.x - x0) * 0.4);`),

  fx('flag', 'Flag', 'PIXEL CLOTH', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 90 }, `
    vec2 centre, local;
    float gp = max(2.0, u_cell * 0.2 * u_radius / 1.5);
    vec2 g = pixelGrid(uv, gp, centre, local);
    vec2 cells = u_res / (gp * u_dpr * u_scale);
    float y = g.y + floor(sin(g.x * 0.25 - t * 4.0) * 2.0 * (0.5 + u_chaos));
    float check = mod(floor(g.x / 3.0) + floor(y / 3.0), 2.0);
    float shadeF = 0.55 + 0.45 * cos(g.x * 0.25 - t * 4.0);
    float inFlag = step(cells.y * 0.25, y) * step(y, cells.y * 0.75) * step(cells.x * 0.15, g.x) * step(g.x, cells.x * 0.85);
    float pole = step(abs(g.x - floor(cells.x * 0.15) + 1.0), 0.5) * step(cells.y * 0.2, g.y);
    return vec2(max(inFlag * (0.25 + 0.75 * check) * shadeF, pole * 0.7) * pixelSq(local), 0.0);`),

  // Logo: the RedLnx symbol from the u_mark texture.
  fx('logoascii', 'ASCII to mark', 'LOGO', { density: 50, size: 1.5, glow: 50, chaos: 30, opacity: 100 }, `
    float ph = fract(t * 0.12);
    float scanX = mix(-0.05, 1.05, smoothstep(0.08, 0.85, ph));
    vec2 m = markUV(p);
    vec2 q = vec2(m.x * 48.0, m.y * 32.0);
    vec2 cid = floor(q);
    vec4 Mc = markTex((cid + 0.5) / vec2(48.0, 32.0), 1.0);
    float lvl = floor(min(5.0, Mc.a * 4.0 + hash(cid + floor(t * 6.0) * u_chaos)));
    float asc = Mc.a < 0.12 ? 0.0 : asciiGlyph(int(lvl), floor(fract(q) * vec2(4.0, 6.0))) * (0.75 + 0.25 * hash(cid + floor(t * 8.0)));
    vec4 M = markTex(m, 0.0);
    float left = step(m.x, scanX);
    float glow = markTex(m, 3.5).a * smoothstep(0.75, 0.95, ph) * u_glow * 1.5;
    float scan = fill(abs(m.x - scanX) * markSize(), 1.0) * step(0.15, m.y) * step(m.y, 0.85) * step(0.06, ph) * step(ph, 0.88);
    float ink = mix(asc, M.a, left) + glow;
    ink_color = mix(markInk(left > 0.5 ? M : Mc), u_color, step(ink, scan));
    return vec2(ink * smoothstep(1.0, 0.94, ph) + scan, scan * 0.6 + glow * 0.3);`),

  fx('logodither', 'Dither resolve', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    float ph = fract(t * 0.12);
    float c = max(1.5, markSize() / 140.0);
    vec2 id; vec2 q = cellOf(p, c, id);
    vec4 M = markTex(markUV((id + 0.5) * c), 1.0);
    float noiseAmt = (1.0 - smoothstep(0.1, 0.7, ph)) * (0.6 + u_chaos * 0.4);
    float on = step(bayer8(id), M.a + (hash(id + floor(t * 12.0)) - 0.5) * noiseAmt * 1.6);
    vec4 V = markTex(markUV(p), 0.0);
    float k = smoothstep(0.7, 0.82, ph);
    ink_color = markInk(k > 0.5 ? V : M);
    return vec2(mix(on * fill(max(abs(q.x), abs(q.y)), c * 0.45), V.a, k) * smoothstep(1.0, 0.95, ph), 0.0);`),

  fx('logopixel', 'Pixel resolve', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 30, opacity: 100 }, `
    float ph = fract(t * 0.12);
    float level = floor(mix(5.0, 0.0, smoothstep(0.05, 0.7, ph)));
    float bs = exp2(level) * markSize() / 128.0;
    vec2 g = floor(p / bs);
    vec4 M = markTex(markUV((g + 0.5) * bs), level);
    vec2 local = fract(p / bs) - 0.5;
    float sq = level > 0.5 ? step(max(abs(local.x), abs(local.y)), 0.46) * step(0.35, M.a) : 0.0;
    vec4 V = markTex(markUV(p), 0.0);
    ink_color = markInk(level > 0.5 ? M : V);
    return vec2((level > 0.5 ? sq * (0.6 + 0.4 * M.a) : V.a) * smoothstep(1.0, 0.95, ph), 0.0);`),

  fx('logohalftone', 'Halftone mark', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    float a = t * 0.1;
    float c = markSize() / (34.0 + u_density * 24.0);
    vec2 id; vec2 q = cellOf(rot(a) * p, c, id);
    vec2 centre = rot(-a) * ((id + 0.5) * c);
    vec4 M = markTex(markUV(centre), 1.5);
    float breathe = 0.7 + 0.3 * sin(t * 1.5 - length(centre) * 0.02);
    ink_color = markInk(M);
    return vec2(fill(length(q), c * 0.55 * sqrt(M.a) * breathe), 0.0);`),

  fx('logoassemble', 'Assemble', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 50, opacity: 100 }, `
    float ph = fract(t * 0.12);
    float spread = 1.0 - smoothstep(0.05, 0.55, ph) + smoothstep(0.85, 1.0, ph);
    float c = markSize() / 70.0;
    vec2 id; vec2 q = cellOf(p, c, id);
    vec2 off = (hash2(id) - 0.5) * markSize() * (0.6 + u_chaos) * spread * spread;
    vec4 M = markTex(markUV((id + 0.5) * c + off), 0.5);
    ink_color = markInk(M);
    return vec2(fill(length(q), c * 0.42 * smoothstep(0.1, 0.6, M.a)) * (0.6 + 0.4 * (1.0 - spread)), spread * 0.2);`),

  fx('logotrace', 'Outline trace', 'LOGO', { density: 50, size: 1.5, glow: 50, chaos: 30, opacity: 100 }, `
    float ph = fract(t * 0.12);
    vec2 m = markUV(p);
    vec4 M = markTex(m, 0.0);
    float edge = fill(abs(markDist(m)), u_radius * 0.5);
    float progress = smoothstep(0.05, 0.6, ph);
    float ang = fract(atan(p.y, p.x) / 6.2832 + 0.25);
    float pen = exp(-pow((ang - progress) * 40.0, 2.0)) * edge * step(ph, 0.62);
    float fillv = M.a * smoothstep(0.6, 0.8, ph) * 0.9;
    ink_color = mix(markInk(M), u_color, step(0.3, pen));
    return vec2((max(edge * step(ang, progress), fillv) + pen) * smoothstep(1.0, 0.95, ph), pen * 0.6);`),

  fx('logoglitch', 'Glitch mark', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 50, opacity: 100 }, `
    float slice = floor(uv.y * 30.0);
    float beat = floor(t * 8.0);
    float hit = step(0.8 - u_chaos * 0.3, hash(vec2(slice, beat))) * step(0.5, hash(vec2(beat, 3.0)));
    vec2 m = markUV(p) + vec2((hash(vec2(slice, beat + 1.0)) - 0.5) * 0.08 * hit, 0.0);
    float split = 0.004 + 0.012 * hit + 0.004 * u_chaos;
    float aR = markTex(m + vec2(split, 0.0), 0.0).a, aG = markTex(m, 0.0).a, aB = markTex(m - vec2(split, 0.0), 0.0).a;
    float ink = max(aR, max(aG, aB));
    float lines = 0.75 + 0.25 * step(0.5, fract(p.y / 3.0));
    ink_color = vec3(aR, aG, aB) / max(ink, 1e-3) * mix(vec3(1.0), u_color, markRed(markTex(m, 0.0)));
    return vec2(ink * lines, hit * 0.2);`),

  fx('logocrt', 'CRT build', 'LOGO', { density: 50, size: 1.5, glow: 50, chaos: 30, opacity: 100 }, `
    float ph = fract(t * 0.12);
    float reveal = mix(-0.05, 1.05, smoothstep(0.05, 0.6, ph));
    vec2 m = markUV(p);
    vec4 M = markTex(m, 0.0);
    float lines = 0.55 + 0.45 * step(0.5, fract(p.y / 3.0));
    float beam = exp(-pow((m.y - reveal) * markSize() / 4.0, 2.0)) * step(0.1, m.x) * step(m.x, 0.9) * step(ph, 0.62);
    float bloom = markTex(m, 3.0).a * u_glow * 0.6 * step(m.y, reveal);
    ink_color = mix(markInk(M), u_color, step(M.a * step(m.y, reveal), beam));
    return vec2((M.a * step(m.y, reveal) * lines * (0.92 + 0.08 * sin(t * 50.0)) + bloom) * smoothstep(1.0, 0.95, ph) + beam * 0.8, beam * 0.5);`),

  fx('logoneon', 'Neon', 'LOGO', { density: 50, size: 1.5, glow: 70, chaos: 30, opacity: 100 }, `
    // One tube along the red outline, one along the white one, each with its own glow.
    vec2 m = markUV(p);
    float dR = markDistC(m, 1), dW = markDistC(m, 2);
    float w = u_radius * 0.6;
    float pulse = 0.5 + 0.5 * sin(t * 1.5);
    float flicker = 1.0 - 0.7 * step(0.96 - u_chaos * 0.06, hash(vec2(floor(t * 10.0), 2.0)));
    float spread = 6.0 + 14.0 * u_glow;
    float gW = exp(-abs(dW) / spread) * markReach(dW) * u_glow * (0.4 + 0.6 * pulse);
    float gR = exp(-abs(dR) / spread) * markReach(dR) * u_glow * (0.4 + 0.6 * pulse);
    vec4 acc = vec4(0.0);
    over(acc, vec3(0.94), (fill(abs(dW), w) + gW * 0.55) * flicker);
    over(acc, u_color, (fill(abs(dR), w) + gR * 0.55) * flicker);
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, max(fill(abs(dR), w), fill(abs(dW), w)) * 0.5 * flicker);`),

  // Spinners: one loader centred, sized on the shorter side of its box; density sets the radius, size the stroke.
  fx('spinarc', 'Arc', 'SPINNER', { density: 40, size: 3,glow: 30, chaos: 30, opacity: 100 }, `
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float r = length(p);
    float head = t * 4.0;
    float len = 0.6 + 2.2 * (0.5 + 0.5 * sin(t * 2.0));
    float on = step(mod(head - atan(p.y, p.x), 6.2832), len);
    float caps = max(fill(length(p - vec2(cos(head), sin(head)) * R), u_radius * 1.2), fill(length(p - vec2(cos(head - len), sin(head - len)) * R), u_radius * 1.2));
    float ring = fill(abs(r - R), u_radius * 1.2);
    return vec2(max(max(ring * on, caps), fill(abs(r - R), u_radius * 0.5) * 0.15) + halo(abs(r - R), u_radius * 1.2, R) * on * 0.5, 0.0);`),

  fx('spindots', 'Dot ring', 'SPINNER', { density: 40, size: 3,glow: 30, chaos: 30, opacity: 100 }, `
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float ink = 0.0;
    for (int k = 0; k < 12; k++) {
      float fk = float(k);
      float ang = fk / 12.0 * 6.2832;
      float life = pow(1.0 - fract(fk / 12.0 - t * 1.2), 2.0);
      ink = max(ink, fill(length(p - vec2(cos(ang), sin(ang)) * R), u_radius * (0.8 + 1.2 * life)) * (0.15 + 0.85 * life));
    }
    return vec2(ink, 0.0);`),

  fx('spinorbit', 'Orbits', 'SPINNER', { density: 40, size: 3,glow: 40, chaos: 40, opacity: 100 }, `
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float squash = 1.0 - u_chaos * 0.6;
    float ink = 0.0;
    for (int k = 0; k < 3; k++) {
      float fk = float(k);
      float ang = t * (2.0 + fk * 0.7) + fk * 2.094;
      float rr = R * (0.45 + fk * 0.3);
      vec2 c = vec2(cos(ang), sin(ang) * squash) * rr;
      ink = max(ink, fill(length(p - c), u_radius * (1.6 - fk * 0.3)) + halo(length(p - c), u_radius, R) * 0.6);
      ink = max(ink, fill(abs(length(p / vec2(1.0, squash)) - rr), 0.4) * 0.15);
    }
    return vec2(ink, 0.0);`),

  fx('spinpulse', 'Pulse', 'SPINNER', { density: 40, size: 3,glow: 30, chaos: 30, opacity: 100 }, `
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float r = length(p);
    float ink = fill(r, u_radius * 2.0 * (0.85 + 0.15 * sin(t * 4.0)));
    for (int k = 0; k < 3; k++) {
      float ph = fract(t * 0.6 + float(k) / 3.0);
      ink = max(ink, fill(abs(r - ph * R * 1.4), u_radius * 0.6 * (1.0 - ph) + 0.3) * (1.0 - ph));
    }
    return vec2(ink, 0.0);`),

  fx('spinbars', 'Bars', 'SPINNER', { density: 40, size: 3,glow: 20, chaos: 30, opacity: 100 }, `
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float w = R * 0.14;
    float ink = 0.0;
    for (int k = 0; k < 5; k++) {
      float fk = float(k);
      float h = R * (0.25 + 0.75 * pow(0.5 + 0.5 * sin(t * 4.0 - fk * 0.7), 2.0));
      ink = max(ink, fill(sdBox(p - vec2((fk - 2.0) * w * 1.8, 0.0), vec2(w * 0.5, h * 0.5)) - w * 0.3 * u_chaos, 0.0));
    }
    return vec2(ink, 0.0);`),

  fx('spinsquares', 'Square walk', 'SPINNER', { density: 40, size: 3,glow: 20, chaos: 30, opacity: 100 }, `
    const vec2 CORNERS[4] = vec2[4](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float ink = 0.0;
    for (int k = 0; k < 3; k++) {
      float fk = float(k);
      float ph = t * 1.2 + fk * 4.0 / 3.0;
      int i0 = int(mod(floor(ph), 4.0));
      vec2 c = mix(CORNERS[i0], CORNERS[(i0 + 1) % 4], smoothstep(0.0, 1.0, fract(ph))) * R * 0.45;
      ink = max(ink, fill(sdBox(p - c, vec2(R * 0.17)) - u_chaos * R * 0.06, 0.0) * (0.4 + 0.3 * fk));
    }
    return vec2(ink, 0.0);`),

  fx('spinaperture', 'Aperture', 'SPINNER', { density: 40, size: 3,glow: 20, chaos: 30, opacity: 100 }, `
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float r = length(p);
    float open = 0.35 + 0.35 * (0.5 + 0.5 * sin(t * 2.0));
    float sector = 6.2832 / 6.0;
    float poly = r * cos(mod(atan(p.y, p.x) + t * 0.8, sector) - sector * 0.5) - open * R;
    float inside = step(r, R);
    return vec2(max(max(step(0.0, poly) * inside * 0.25, fill(abs(poly), u_radius * 0.5) * inside), fill(abs(r - R), u_radius * 0.8)), 0.0);`),

  fx('spinhex', 'Hex draw', 'SPINNER', { density: 40, size: 3,glow: 30, chaos: 30, opacity: 100 }, `
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float d = sdHex(rot(t * 0.3) * p, R * 0.8);
    float cyc = fract(t * 0.5);
    float drawTo = cyc < 0.5 ? cyc * 2.0 : 1.0;
    float eraseTo = cyc < 0.5 ? 0.0 : (cyc - 0.5) * 2.0;
    float af = fract(atan(p.y, p.x) / 6.2832 + 0.25);
    float line = fill(abs(d), u_radius * 0.7);
    return vec2(line * step(eraseTo, af) * step(af, drawTo) + line * 0.08, 0.0);`),

  fx('spinbrackets', 'Brackets', 'SPINNER', { density: 40, size: 3,glow: 40, chaos: 30, opacity: 100 }, `
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float ph = 0.5 + 0.5 * sin(t * 2.0);
    vec2 q = rot(t * 0.6 * (1.0 - u_chaos * 0.5)) * p;
    float c = R * mix(0.9, 0.55, ph), a = R * mix(0.25, 0.55, ph), w = u_radius * 0.5;
    vec2 A = vec2(-c), B = vec2(c);
    float d = min(min(seg(q, A, A + vec2(a, 0.0)), seg(q, A, A + vec2(0.0, a))), min(seg(q, B, B - vec2(a, 0.0)), seg(q, B, B - vec2(0.0, a))));
    float core = fill(sdBox(q, vec2(R * 0.12 * ph)), 0.0);
    return vec2(max(fill(d, w), core) + halo(d, w, R) * 0.5, core * 0.3);`),

  fx('spinstar', 'Star', 'SPINNER', { density: 40, size: 3,glow: 30, chaos: 30, opacity: 100 }, `
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float ink = 0.0;
    for (int k = 0; k < 4; k++) {
      float fk = float(k);
      vec2 q = rot(t * 2.5 - fk * 0.18) * p;
      float d = sdStar5(vec2(q.x, -q.y), R * (0.75 + 0.08 * sin(t * 3.0)), 0.42);
      ink = max(ink, k == 0 ? fill(d, 0.0) : fill(abs(d), u_radius * 0.4) * (0.5 - fk * 0.12));
    }
    return vec2(ink, 0.0);`),

  fx('spininfinity', 'Infinity', 'SPINNER', { density: 40, size: 3,glow: 40, chaos: 30, opacity: 100 }, `
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float best = 1e9, bs = 0.0;
    vec2 prev = vec2(R * 1.3, 0.0);
    for (int i = 1; i <= 64; i++) {
      float s = float(i) / 64.0 * 6.2832;
      vec2 pt = vec2(cos(s), sin(s) * cos(s)) * R * 1.3;
      float d = seg(p, prev, pt);
      if (d < best) { best = d; bs = float(i) / 64.0; }
      prev = pt;
    }
    float age = fract(fract(t * 0.5) - bs);
    return vec2(fill(best, u_radius * 0.6) * (0.1 + 0.9 * pow(1.0 - age, 3.0)), step(age, 0.03) * 0.3);`),

  fx('spinclock', 'Clock', 'SPINNER', { density: 40, size: 3,glow: 20, chaos: 30, opacity: 100 }, `
    float R = min(u_res.x, u_res.y) / u_dpr * (0.12 + 0.22 * u_density);
    float r = length(p);
    float a = atan(p.x, -p.y);
    float tk = fract(a / 6.2832 * 12.0 + 0.5) - 0.5;
    float ticks = fill(abs(tk) * 6.2832 / 12.0 * r, u_radius * 0.35) * step(R * 0.8, r) * step(r, R);
    float hand = t * 1.5;
    float hline = seg(p, vec2(0.0), vec2(sin(hand), -cos(hand)) * R * 0.75);
    float sweep = exp(-mod(hand - a, 6.2832) / 6.2832 * 8.0) * step(r, R * 0.75) * 0.25;
    return vec2(max(max(ticks, fill(hline, u_radius * 0.6)), max(sweep, fill(r, u_radius * 1.2))), 0.0);`),

  // Transfer
  fx('xferpackets', 'Packets', 'TRANSFER', { density: 50, size: 1.5, glow: 40, chaos: 40, opacity: 100 }, `
    float L = u_res.x / u_dpr / u_scale * 0.32;
    vec2 A = vec2(-L, 0.0), B = vec2(L, 0.0);
    float H = 40.0 + 60.0 * u_chaos;
    float ends = max(fill(abs(sdBox(p - A, vec2(26.0, 20.0)) - 3.0), u_radius * 0.4), fill(abs(sdBox(p - B, vec2(26.0, 20.0)) - 3.0), u_radius * 0.4));
    float ink = 0.0;
    for (int k = 0; k < 6; k++) {
      float s = fract(t * 0.35 + float(k) / 6.0);
      float lift = sin(3.1416 * s);
      vec2 c = vec2(mix(A.x, B.x, s), -lift * H);
      ink = max(ink, fill(sdBox(rot(s * 3.1416) * (p - c), vec2(4.0 + 3.0 * lift)), 0.0) * (0.3 + 0.7 * lift));
    }
    float sx = clamp((p.x - A.x) / (B.x - A.x), 0.0, 1.0);
    float path = fill(abs(p.y + sin(3.1416 * sx) * H), 0.5) * step(0.5, fract(p.x / 8.0 - t)) * step(A.x, p.x) * step(p.x, B.x) * 0.3;
    float pulse = exp(-fract(t * 0.35 * 6.0) * 5.0) * step(0.0, p.x);
    return vec2(max(max(ends * (0.6 + 0.4 * pulse), ink), path), pulse * ends * 0.5);`),

  fx('xferbeam', 'Bit beam', 'TRANSFER', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    float L = u_res.x / u_dpr / u_scale * 0.35;
    float tube = step(abs(p.x), L) * step(abs(p.y), 18.0);
    float gp = max(1.0, 1.6 * u_radius / 1.5);
    vec2 g = floor((p - vec2(t * 80.0 * (1.0 + u_chaos), 0.0)) / gp);
    vec2 cid = floor(g / vec2(4.0, 7.0));
    float bits = glyph(int(step(0.5, hash(cid))), vec2(mod(g.x, 4.0), mod(g.y, 7.0) - 1.0)) * step(0.3, hash(cid + 3.0));
    float prog = fract(t * 0.15);
    float bar = step(abs(p.y - 30.0), 1.5) * step(abs(p.x), L) * (step(p.x, -L + prog * 2.0 * L) * 0.85 + 0.15);
    float ends = max(fill(abs(length(p - vec2(-L - 20.0, 0.0)) - 14.0), u_radius * 0.5), fill(abs(length(p - vec2(L + 20.0, 0.0)) - 14.0), u_radius * 0.5));
    float walls = fill(abs(abs(p.y) - 18.0), 0.5) * step(abs(p.x), L) * 0.35;
    return vec2(max(max(bits * tube * smoothstep(L, L * 0.6, abs(p.x)), bar), max(ends, walls)), 0.0);`),

  fx('xfersheets', 'Photo flight', 'TRANSFER', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    float L = u_res.x / u_dpr / u_scale * 0.3;
    float H = 50.0 + 50.0 * u_chaos;
    float ink = 0.0;
    for (int k = 0; k < 4; k++) {
      float s = fract(t * 0.3 + float(k) / 4.0);
      float e = s * s * (3.0 - 2.0 * s);
      vec2 q = rot((e - 0.5) * 0.8) * (p - vec2(mix(-L, L, e), -sin(3.1416 * e) * H));
      float photoArea = fill(sdBox(q - vec2(0.0, -1.5), vec2(12.0, 7.0)), 0.0);
      ink = max(ink, fill(sdBox(q, vec2(16.0, 12.0)) - 2.0, 0.0) * (0.35 + 0.4 * photoArea));
    }
    for (int j = 0; j < 3; j++) {
      float fj = float(j);
      ink = max(ink, max(fill(abs(sdBox(p - vec2(-L, 4.0 - fj * 4.0), vec2(16.0, 12.0)) - 2.0), 0.5), fill(abs(sdBox(p - vec2(L, 4.0 - fj * 4.0), vec2(16.0, 12.0)) - 2.0), 0.5)) * 0.5);
    }
    return vec2(ink, 0.0);`),

  fx('xferwormhole', 'Wormhole', 'TRANSFER', { density: 50, size: 1.5, glow: 40, chaos: 40, opacity: 100 }, `
    float W = u_res.x / u_dpr / u_scale;
    float ink = 0.0;
    for (int side = 0; side < 2; side++) {
      float dir = side == 0 ? 1.0 : -1.0;
      vec2 v = p - vec2(-dir * W * 0.22, 0.0);
      float r = length(v);
      float arms = pow(0.5 + 0.5 * cos((atan(v.y, v.x) + log(r + 1.0) * 2.5 * dir - t * 2.0 * dir) * 3.0), 6.0);
      ink = max(ink, arms * exp(-r / 90.0) * smoothstep(3.0, 14.0, r) + fill(r, 4.0) + halo(r, 4.0, 60.0) * 0.5);
    }
    float bridge = fill(abs(p.y + sin((p.x / W + 0.5) * 3.1416) * 8.0 * u_chaos), 0.5) * step(abs(p.x), W * 0.18) * step(0.5, fract(p.x / 10.0 - t * 2.0)) * 0.4;
    return vec2(max(ink, bridge), 0.0);`),

  fx('xfergrid', 'Library fill', 'TRANSFER', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    vec2 cell = vec2(40.0, 30.0);
    vec2 gi = floor(p / cell + vec2(3.0, 2.0));
    vec2 local = p - (gi - vec2(3.0, 2.0) + 0.5) * cell;
    float inGrid = step(0.0, gi.x) * step(gi.x, 5.0) * step(0.0, gi.y) * step(gi.y, 3.0);
    float idx = gi.y * 6.0 + gi.x;
    float progress = fract(t * 0.12) * 30.0;
    float filled = step(idx, progress - 1.0);
    float current = step(abs(idx - floor(progress)), 0.1);
    float thumb = sdBox(local, vec2(16.0, 11.0)) - 2.0;
    float scan = fill(abs(local.y - (fract(progress) * 22.0 - 11.0)), 0.6) * fill(thumb, 0.0) * current;
    float ink = max(max(fill(abs(thumb), 0.5) * 0.35, fill(thumb, 0.0) * filled * (0.45 + 0.35 * hash(gi))), scan);
    return vec2(ink * inGrid, scan * 0.5);`),

  fx('xferingest', 'Card ingest', 'TRANSFER', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    float W = u_res.x / u_dpr / u_scale;
    vec2 A = vec2(-W * 0.25, 0.0), B = vec2(W * 0.25, 0.0);
    vec2 q = p - A;
    float card = max(sdBox(q, vec2(18.0, 24.0)) - 2.0, (q.x - q.y - 32.0) * 0.7071);
    float contacts = step(abs(q.y + 14.0), 5.0) * step(0.5, fract(q.x / 5.0)) * step(abs(q.x + 2.0), 12.0) * 0.6;
    float led = fill(length(q - vec2(-10.0, 16.0)), 2.0) * step(0.5, fract(t * 4.0));
    vec2 d = p - B;
    float disk = fill(abs(abs(d.x) - 22.0), u_radius * 0.5) * step(abs(d.y), 14.0);
    for (int j = 0; j < 3; j++) disk = max(disk, fill(abs(length(vec2(d.x, (d.y - (float(j) - 1.0) * 14.0) / 0.35)) - 22.0) * 0.35, u_radius * 0.5));
    float stream = 0.0;
    for (int k = 0; k < 10; k++) {
      float fk = float(k);
      float s = fract(t * 0.6 + fk / 10.0);
      vec2 c = mix(A + vec2(24.0, 0.0), B - vec2(26.0, 0.0), s) + vec2(0.0, sin(s * 6.2832 + fk) * 4.0 * u_chaos);
      stream = max(stream, fill(sdBox(p - c, vec2(2.5)), 0.0) * sin(3.1416 * s));
    }
    return vec2(max(max(fill(abs(card), u_radius * 0.5), max(contacts, led)), max(disk, stream)), led * 0.5);`),

  // Denoise
  fx('dntiles', 'Tile pass', 'DENOISE', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100, color: '#e7dfce' }, `
    float T = 64.0;
    vec2 tiles = floor(u_res / (T * u_dpr));
    vec2 ti = floor(uv * tiles);
    float idx = ti.y * tiles.x + ti.x;
    float progress = fract(t * 0.08) * (tiles.x * tiles.y + 6.0);
    float done = step(idx, progress - 1.0);
    float current = step(abs(idx - floor(progress)), 0.1);
    float grain = (hash(floor(p / max(u_radius * 0.8, 1.0)) + floor(t * 20.0)) - 0.5) * (0.6 + u_chaos * 0.4);
    float v = clamp(photo(p) + grain * (1.0 - done), 0.0, 1.0);
    vec2 local = fract(uv * tiles);
    float frame = step(min(min(local.x, 1.0 - local.x), min(local.y, 1.0 - local.y)) * T, 1.5) * current;
    float scan = step(abs(local.y - fract(progress)), 0.02) * current;
    ink_color = mix(u_color, vec3(0.93, 0.26, 0.33), max(frame, scan));
    return vec2(v * 0.85 + frame + scan * 0.6, (frame + scan) * 0.3);`),

  fx('dniso', 'ISO countdown', 'DENOISE', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100, color: '#e7dfce' }, `
    float ph = fract(t * 0.1);
    float k = smoothstep(0.1, 0.85, ph);
    float sigma = pow(1.0 - k, 1.5);
    float fine = hash(floor(p / 1.5) + floor(t * 24.0)) - 0.5;
    float blotch = noise(p * 0.08 + t * 3.0) - 0.5;
    float v = clamp(photo(p) + sigma * (fine * 0.8 + blotch * 0.6 * (0.5 + u_chaos)), 0.0, 1.0);
    float iso = floor(mix(12800.0, 100.0, k) / 100.0) * 100.0;
    float W = u_res.x / u_dpr / u_scale, H = u_res.y / u_dpr / u_scale;
    vec2 g = floor((p - vec2(-W * 0.5 + 16.0, H * 0.5 - 26.0)) / 2.0);
    float digits = 0.0;
    for (int i = 0; i < 5; i++) {
      float place = pow(10.0, float(4 - i));
      float dgt = mod(floor(iso / place), 10.0);
      if (iso >= place || i == 4) digits = max(digits, glyph(int(dgt), g - vec2(float(i) * 4.0, 0.0)));
    }
    return vec2(v * 0.85 + digits, digits * 0.4);`),

  fx('dnlens', 'Clean lens', 'DENOISE', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100, color: '#e7dfce' }, `
    float W = u_res.x / u_dpr / u_scale, H = u_res.y / u_dpr / u_scale;
    vec2 c = vec2(sin(t * 0.5) * W * 0.3, cos(t * 0.37) * H * 0.25);
    float R = 60.0 + 40.0 * u_density;
    float grain = (hash(floor(p / max(u_radius * 0.8, 1.0)) + floor(t * 20.0)) - 0.5) * (0.6 + u_chaos * 0.4);
    float inside = fill(length(p - c), R);
    float v = mix(clamp(photo(p) + grain, 0.0, 1.0), photo(c + (p - c) * 0.75), inside);
    float ring = fill(abs(length(p - c) - R), u_radius * 0.5);
    float ticks = fill(abs(fract(atan(p.y - c.y, p.x - c.x) / 6.2832 * 24.0) - 0.5) * 6.2832 / 24.0 * R, 0.6) * step(abs(length(p - c) - R - 6.0), 3.0);
    ink_color = mix(u_color, vec3(0.93, 0.26, 0.33), max(ring, ticks));
    return vec2(v * 0.85 + max(ring, ticks), ring * 0.4);`),

  fx('xferscene', 'Transfer', 'TRANSFER', { density: 50, size: 1.5, glow: 50, chaos: 30, opacity: 100 }, `
${XFER_SETUP}
    {
${XFER_KEYS('ph')}
      hiX = kpos.x;
      hiAmt = kop * step(0.08, ph) * step(ph, 0.92);
    }
${XFER_BACK}
    // Motion trail: earlier positions of the sheet as fading accent outlines.
    for (int k = 4; k >= 1; k--) {
      float s = ph - float(k) * 0.022;
      if (s < 0.0) continue;
${XFER_KEYS('s')}
      float d = sdRBox(rot(radians(key.z)) * (p - kpos) / key.w, vec2(0.75, 0.925) * rem, vec4(rem * 0.125));
      over(acc, red, fill(abs(d), lw * 1.5) * kop * (0.3 - float(k) * 0.06) * (0.5 + u_glow));
    }
    {
${XFER_KEYS('ph')}
${XFER_SHEET('kpos', 'key.z', 'key.w', 'kop')}
    }
${XFER_FRONT}
${XFER_END}`),

  fx('xferstream', 'Transfer stream', 'TRANSFER', { density: 50, size: 1.5, glow: 50, chaos: 30, opacity: 100 }, `
${XFER_SETUP}
    {
${XFER_KEYS('ph')}
      hiX = kpos.x;
      hiAmt = kop;
    }
${XFER_BACK}
    {
      // The destination fills up behind its front.
      vec2 q = p - ct;
      float body = sdRBox(q, vec2(FW, FH) * 0.5 - lw, vec4(rad, rad, rad, 0.0));
      over(acc, red, fill(body, 0.0) * step(FH * 0.5 - fract(T / 20.8) * FH, q.y) * 0.35);
    }
    // Three sheets a third of a cycle apart, each carrying a tiny photo.
    for (int j = 2; j >= 0; j--) {
      float s = fract(ph + float(j) / 3.0);
${XFER_KEYS('s')}
${XFER_SHEET('kpos', 'key.z', 'key.w', 'kop', `
      float ridge = 0.15 * hb.y + 0.25 * hb.y * sin(q.x / hb.x * 2.5 + float(j) * 2.0);
      float inPhoto = step(abs(q.x), hb.x * 0.7) * step(-hb.y * 0.45, q.y) * step(q.y, hb.y * 0.75);
      over(acc, cMuted, inPhoto * 0.25 * kop);
      over(acc, cBorder * 0.6, inPhoto * step(ridge, q.y) * kop);
      over(acc, red, fill(length(q - vec2(-hb.x * 0.25, -hb.y * 0.15)), hb.x * 0.18) * kop);`)}
    }
    {
      // Counter above the destination.
      float n = mod(floor(T / 2.6 * 3.0), 100.0);
      vec2 g = floor((p - (ct + vec2(-FW * 0.15, -FH * 0.5 - 1.4 * rem))) / max(1.0, rem * 0.1));
      over(acc, red, max(glyph(int(floor(n / 10.0)), g), glyph(int(mod(n, 10.0)), g - vec2(4.0, 0.0))));
    }
${XFER_FRONT}
${XFER_END}`),

  fx('xferteleport', 'Transfer teleport', 'TRANSFER', { density: 50, size: 1.5, glow: 50, chaos: 30, opacity: 100 }, `
${XFER_SETUP}
    float gone = smoothstep(0.08, 0.32, ph);
    float formed = smoothstep(0.62, 0.85, ph);
    float drop = smoothstep(0.85, 1.0, ph);
    hiX = mix(chX0, chX1, smoothstep(0.25, 0.75, ph));
    hiAmt = step(0.2, ph) * step(ph, 0.8) * 1.5;
${XFER_BACK}
    {
      // The packet: a bundle of accent pixels running along the channel.
      float spread = exp(-pow((p.x - hiX) / (1.2 * rem), 2.0)) * step(abs(p.y), 1.4 * rem);
      over(acc, red, step(1.0 - spread * 0.8, hash(floor(p / (0.18 * rem)) + floor(T * 20.0))) * step(0.22, ph) * step(ph, 0.78));
    }
    {
      // The sheet breaks into pixels at the source, re-forms over the destination and drops in.
      float atTarget = step(0.5, ph);
      vec2 pos = mix(rest + vec2(0.0, -0.6 * rem * gone), rest + vec2(travel, mix(-1.4, 0.4, drop) * rem), atTarget);
      float cell = hash(floor((p - pos) / (0.15 * rem)));
      float alpha = atTarget > 0.5
        ? step(cell, formed) * step(0.62, ph) * (1.0 - smoothstep(0.93, 1.0, ph))
        : step(gone, cell) * smoothstep(0.0, 0.05, ph) * step(ph, 0.33);
${XFER_SHEET('pos', 'mix(-4.0, 2.0, atTarget)', '1.0', 'alpha')}
    }
${XFER_FRONT}
${XFER_END}`),

  // The photos seen so far as one heap of prints, seen from three quarters: sixty flat sheets lying
  // on each other, each a thickness higher than the last, turned and slipped more at the bottom
  // than at the top so the heap stands wide at its base, edges and corners sticking out on both
  // sides, a few slid off the side. Value 0 is the heap's height (a sixtieth per sheet), value 1
  // where the current photo stands in its collection (the top sheet leans with it). The seed
  // gives each sheet its format, size, turn, slip, landing direction and picture. Sheets whose
  // share of value 0 is partial are still in the air and land as MotionOverlay morphs the value
  // in; t restarts at each landing for the flash and the sparks, then the overlay rests.
  fx('xferpile', 'Photo pile', 'TRANSFER', { density: 50, size: 1.5, glow: 50, chaos: 30, opacity: 100, values: [0.5, 0.5, 0.5] }, `
    float W = u_res.x / u_dpr / u_scale, H = u_res.y / u_dpr / u_scale;
    float rem = min(W / 5.0, H / 6.0);
    float T = t / 0.578;
    vec3 cBorder = vec3(0.302), cBody = vec3(0.071, 0.071, 0.082), cElev = vec3(0.086, 0.086, 0.098), cMuted = vec3(0.502, 0.502, 0.522);
    vec3 red = u_color;
    float lw = max(0.5, rem / 32.0);
    // Oblique view: a face's depth axis runs up the screen at 'fore' of its length, skewed right.
    float fore = 0.6, skew = 0.3;
    float faceH = 0.925 * rem * fore;
    float n = dataValue(0) * 60.0;
    float lean = (dataValue(1) - 0.5) * 0.2;
    float scatter = 0.4 + 2.0 * u_chaos;
    float thick = (H - 2.0 * faceH - 1.6 * rem) / 59.0;
    float y0 = H * 0.5 - faceH - 0.6 * rem;
    float pulse = exp(-T * 2.5);
    vec4 acc = vec4(0.0);
    float hot = 0.0;
    {
      // The heap's shadow on the ground.
      vec2 s = (p - vec2(0.3 * rem, y0 + 0.4 * rem)) / vec2(rem * 2.2, faceH * 1.4);
      over(acc, vec3(0.0), smoothstep(1.0, 0.3, length(s)) * 0.35 * smoothstep(0.0, 0.5, n));
    }
    for (int i = 0; i < 60; i++) {
      float fi = float(i);
      float a = clamp(n - fi, 0.0, 1.0);
      if (a <= 0.0) break;
      float r1 = hash1(fi + 1.0), r2 = hash1(fi + 41.0), r3 = hash1(fi + 77.0), r4 = hash1(fi + 113.0), r5 = hash1(fi + 151.0), r6 = hash1(fi + 199.0), r7 = hash1(fi + 233.0), r8 = hash1(fi + 271.0);
      float h = fi / 59.0;
      // 1 on the top sheet, 0 once another lies on it; buried edges dim down the heap.
      float tp = clamp(fi + 2.0 - n, 0.0, 1.0);
      float fade = clamp(1.0 - max(n - 1.0 - fi, 0.0) * 0.012, 0.45, 1.0);
      float lift = 1.0 - a;
      float op = smoothstep(0.0, 0.4, a);
      // This sheet's lot: format and size; one in eight has slid off the side.
      float land = step(0.5, r4);
      vec2 hb = mix(vec2(0.75, 0.925), vec2(0.925, 0.75), land) * rem * (0.9 + 0.2 * r5);
      vec4 rc = vec4(min(hb.x, hb.y) * 0.14);
      float slid = step(0.875, r8) * (1.0 - tp);
      // Where it lies: its step up the heap, slipped and turned more near the base, so the heap
      // widens downward.
      float spread = mix(1.3, 0.45, h) * scatter;
      vec2 rest = vec2((r1 - 0.5) * spread * rem + slid * sign(r1 - 0.5) * 1.1 * rem, y0 - fi * thick + (r3 - 0.5) * 0.25 * rem * scatter * (1.0 - tp));
      float tilt = (r2 - 0.5) * mix(0.9, 0.35, h) * scatter + slid * sign(r2 - 0.5) * 0.5 + lean * tp;
      // The landing: in from its own direction, a little larger, turning its own way.
      float from = (r7 - 0.5) * 2.0;
      vec2 path = vec2(sin(from), -cos(from)) * mix(1.8, 0.8, h) * rem;
      float tumble = (r5 - 0.5) * 0.8;
      for (int k = 3; k >= 1; k--) {
        float l = lift + float(k) * 0.14;
        if (l > 1.0) continue;
        vec2 s = (p - rest - path * l) / (1.0 + 0.3 * l);
        float v = -s.y / fore;
        float td = sdRBox(rot(tilt + tumble * l) * vec2(s.x - skew * v, v), hb, rc);
        over(acc, red, fill(abs(td), lw * 1.5) * a * lift * 4.0 * (0.3 - float(k) * 0.06) * (0.5 + u_glow));
      }
      float ang = tilt + tumble * lift, sc = 1.0 + 0.3 * lift;
      vec2 pos = rest + path * lift;
      vec2 s = (p - pos) / sc;
      float v = -s.y / fore;
      vec2 q = rot(ang) * vec2(s.x - skew * v, v);
      float d = sdRBox(q, hb, rc);
      if (lift > 0.001) {
        // A sheet in the air casts its shadow onto the heap, farther down the higher it is.
        vec2 ss = (p - pos - vec2(0.25, 0.3 + 0.9 * lift) * rem) / sc;
        float sv = -ss.y / fore;
        float sd = sdRBox(rot(ang) * vec2(ss.x - skew * sv, sv), hb, rc);
        over(acc, vec3(0.0), smoothstep(rem * 0.5, -rem * 0.2, sd) * 0.35 * lift * op);
      }
      over(acc, red, exp(-max(d, 0.0) / (rem * 0.5)) * pulse * tp * u_glow * op);
      over(acc, mix(cBody, cElev, max(tp, 0.3 * r6)), fill(d, 0.0) * op);
      // The top sheet carries a tiny picture: a horizon with a sun, or a figure.
      float inPhoto = step(abs(q.x), hb.x * 0.7) * step(-hb.y * 0.45, q.y) * step(q.y, hb.y * 0.75);
      over(acc, cMuted, inPhoto * 0.25 * tp * op);
      if (r4 < 0.5) {
        float ridge = 0.15 * hb.y + 0.25 * hb.y * sin(q.x / hb.x * (1.5 + 2.0 * r6) + fi * 2.0);
        over(acc, cBorder * 0.6, inPhoto * step(ridge, q.y) * tp * op);
        over(acc, red, fill(length(q - vec2((r6 - 0.5) * hb.x, -hb.y * 0.15)), hb.x * 0.18) * tp * op);
      } else {
        vec2 fc = vec2((r6 - 0.5) * 0.5 * hb.x, 0.0);
        float head = fill(length(q - fc - vec2(0.0, -hb.y * 0.05)), hb.x * 0.17);
        float body = fill(sdRBox(q - fc - vec2(0.0, hb.y * 0.5), vec2(hb.x * 0.3, hb.y * 0.3), vec4(hb.x * 0.15)), 0.0);
        over(acc, cBorder * 0.6, max(head, body) * inPhoto * tp * op);
        over(acc, red, fill(length(q + vec2(fc.x, 0.0) - vec2(sign(0.5 - r6) * hb.x * 0.45, -hb.y * 0.3)), hb.x * 0.08) * tp * op);
      }
      float corner = step(dot(q - vec2(hb.x, -hb.y), vec2(-0.7071, 0.7071)), 0.45 * hb.x);
      float edge = fill(abs(d), lw);
      over(acc, red, fill(d, 0.0) * corner * op * fade * mix(0.35, 1.0, tp));
      over(acc, mix(cBorder, red, tp), edge * op * fade * mix(0.75, 1.0, tp));
      hot = max(hot, (edge + fill(d, 0.0) * corner) * tp * pulse * 0.5 * op);
      // Sparks: accent pixels scattered on a ring that leaves the sheet as it lands.
      if (tp > 0.5 && pulse > 0.02) {
        vec2 g = floor((p - pos) / (0.16 * rem));
        float ring = exp(-pow((length(g) * 0.16 * rem - (1.0 - pulse) * 2.0 * rem) / (0.4 * rem), 2.0));
        float spark = step(1.0 - 0.3 * ring, hash(g + floor(T * 24.0))) * pulse * (1.0 - fill(d, 0.0)) * op;
        over(acc, red, spark);
        hot = max(hot, spark * 0.5);
      }
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  // Pictogram
  fx('logosplit', 'Split', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 30, opacity: 100 }, `
    float ph = fract(t * 0.15);
    float e = smoothstep(0.1, 0.35, ph) * (1.0 - smoothstep(0.55, 0.8, ph));
    e *= 1.0 + 0.25 * sin(ph * 40.0) * smoothstep(0.55, 0.8, ph) * (1.0 - smoothstep(0.8, 0.95, ph));
    vec2 m = markUV(p);
    vec4 acc = vec4(0.0);
    for (int k = 3; k >= 0; k--) {
      float ek = e * (1.0 - float(k) * 0.12);
      vec2 oR = vec2(-0.09, 0.07) * ek * (1.0 + u_chaos), oW = vec2(0.07, -0.06) * ek * (1.0 + u_chaos);
      vec4 R = markTex(m - oR, 0.0), Wt = markTex(m - oW, 0.0);
      float a = k == 0 ? 1.0 : 0.12 * e;
      over(acc, u_color, R.a * markRed(R) * a);
      over(acc, vec3(0.94), Wt.a * (1.0 - markRed(Wt)) * a);
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, 0.0);`),

  fx('logoshine', 'Shine', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 30, opacity: 100 }, `
    vec2 m = markUV(p);
    vec4 M = markTex(m, 0.0);
    float band = exp(-pow((dot(m, vec2(0.7, 0.4)) - (fract(t * 0.25) * 2.2 - 0.6)) * 14.0, 2.0));
    // Bevel lit from the top left: the distance gradient gives the edge direction.
    float d = markDist(m), e = 1.5 / markSize();
    vec2 n = normalize(vec2(markDist(m + vec2(e, 0.0)) - d, markDist(m + vec2(0.0, e)) - d) + 1e-5);
    float bevel = 1.0 - clamp(-d / 5.0, 0.0, 1.0);
    float light = clamp(0.5 + 0.5 * dot(-n, normalize(vec2(-1.0, -1.0))) * bevel, 0.0, 1.0);
    ink_color = mix(markInk(M) * (0.75 + 0.5 * light), vec3(1.0), band * 0.8);
    return vec2(M.a, band * M.a * 0.6);`),

  fx('logoemboss', 'Emboss', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 30, opacity: 100 }, `
    // Height rises over a bevel inside the outline; its slope gives the normal.
    vec2 m = markUV(p);
    vec4 M = markTex(m, 0.0);
    float B = 6.0 + 10.0 * u_chaos, e = 1.0 / markSize();
    float h = clamp(-markDist(m) / B, 0.0, 1.0);
    float hx = clamp(-markDist(m + vec2(e, 0.0)) / B, 0.0, 1.0), hy = clamp(-markDist(m + vec2(0.0, e)) / B, 0.0, 1.0);
    vec3 n = normalize(vec3(-(hx - h) * B, -(hy - h) * B, 1.0));
    vec3 L = normalize(vec3(cos(t), sin(t), 0.8));
    float diff = max(dot(n, L), 0.0);
    float spec = pow(max(dot(reflect(-L, n), vec3(0.0, 0.0, 1.0)), 0.0), 20.0 + u_chaos * 40.0);
    ink_color = clamp(markInk(M) * (0.35 + 0.75 * diff) + spec * 0.6, 0.0, 1.0);
    return vec2(M.a, spec * M.a * 0.5);`),

  fx('logofill', 'Liquid fill', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    float ph = fract(t * 0.1);
    vec2 m = markUV(p);
    vec4 M = markTex(m, 0.0);
    float level = mix(0.95, 0.1, smoothstep(0.05, 0.8, ph));
    float surface = level + (0.012 * sin(m.x * 25.0 + t * 4.0) + 0.008 * sin(m.x * 11.0 - t * 3.0)) * (1.0 + u_chaos);
    float edge = fill(abs(markDist(m)), u_radius * 0.4) * 0.6;
    float liquid = M.a * step(surface, m.y);
    float crest = exp(-pow((m.y - surface) * 300.0, 2.0)) * M.a;
    ink_color = markInk(M);
    return vec2(max(edge, liquid + crest) * smoothstep(1.0, 0.94, ph), crest * 0.6);`),

  fx('logobleed', 'Ink bleed', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    float ph = fract(t * 0.12);
    vec2 m = markUV(p);
    vec4 M = markTex(m, 0.0);
    float th = mix(-0.2, 1.2, smoothstep(0.05, 0.7, ph));
    float field = (1.0 - clamp(-markDist(m) / (markSize() * 0.12), 0.0, 1.0)) + fbm(m * 12.0 + t * 0.2) * (0.3 + u_chaos * 0.4);
    float reveal = smoothstep(th, th - 0.05, field);
    float wet = exp(-pow((field - th) * 30.0, 2.0)) * M.a;
    ink_color = markInk(M) * (1.0 - wet * 0.35);
    return vec2((M.a * reveal + wet * 0.6) * smoothstep(1.0, 0.94, ph), 0.0);`),

  fx('logodissolve', 'Burn away', 'LOGO', { density: 50, size: 1.5, glow: 40, chaos: 40, opacity: 100 }, `
    float ph = fract(t * 0.12);
    float k = smoothstep(0.1, 0.5, ph) * (1.0 - smoothstep(0.6, 0.95, ph));
    vec2 m = markUV(p);
    vec4 M = markTex(m, 0.0);
    float n = fbm(m * 8.0 + 3.0) * 0.7 + 0.3 * noise(m * 40.0);
    float alive = smoothstep(k, k + 0.04, n);
    float edge = exp(-pow((n - k) * 40.0, 2.0)) * step(0.01, k);
    float embers = step(0.985 - u_chaos * 0.01, hash(floor(p / 2.0) + floor(t * 12.0))) * markTex(m + vec2(0.0, 0.08 + 0.1 * fract(t)), 2.5).a * k * 4.0;
    ink_color = mix(markInk(M), mix(u_color, vec3(1.0), 0.5), clamp(edge + embers, 0.0, 1.0));
    return vec2(M.a * alive + M.a * edge * 0.8 + embers, edge * M.a * 0.6);`),

  fx('logopulse', 'Heartbeat', 'LOGO', { density: 50, size: 1.5, glow: 40, chaos: 30, opacity: 100 }, `
    float beat = pow(0.5 + 0.5 * sin(t * 2.5), 6.0);
    vec2 m = markUV(p / (1.0 + 0.05 * beat));
    vec4 M = markTex(m, 0.0);
    float rings = 0.0;
    for (int k = 0; k < 3; k++) {
      float ph = fract(t * 0.4 + float(k) / 3.0);
      float sk = 1.0 + ph * (0.6 + u_chaos * 0.6);
      rings = max(rings, fill(abs(markDist(markUV(p / sk)) * sk), u_radius * 0.5) * (1.0 - ph) * 0.5);
    }
    ink_color = mix(markInk(M), u_color, step(M.a, rings));
    return vec2(max(M.a, rings) + markTex(m, 3.5).a * beat * u_glow * 0.6, beat * M.a * 0.2);`),

  fx('logoshatter', 'Shatter', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    float ph = fract(t * 0.12);
    float k = smoothstep(0.15, 0.45, ph) * (1.0 - smoothstep(0.6, 0.9, ph));
    float S = markSize() / (5.0 + u_density * 6.0);
    vec2 q = p / S;
    vec2 ip = floor(q), fp = fract(q);
    float d1 = 8.0, d2 = 8.0;
    vec2 best = vec2(0.0);
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
      vec2 o = vec2(float(x), float(y));
      vec2 r = o + hash2(ip + o) - fp;
      float d = dot(r, r);
      if (d < d1) { d2 = d1; d1 = d; best = ip + o; } else if (d < d2) { d2 = d; }
    }
    vec2 centre = (best + hash2(best)) * S;
    vec2 dir = normalize(centre + vec2(1e-3));
    vec2 off = (dir * markSize() * 0.25 + (hash2(best + 7.0) - 0.5) * markSize() * 0.3 * u_chaos) * k;
    float ang = (hash(best + 3.0) - 0.5) * 1.5 * k;
    vec2 src = rot(ang) * (p - centre - off) + centre;
    vec4 M = markTex(markUV(src), 0.0);
    float crack = fill((sqrt(d2) - sqrt(d1)) * S * 0.5, 0.6) * step(0.02, k) * markTex(markUV(p), 1.0).a;
    ink_color = mix(markInk(M), u_color, step(M.a, crack));
    return vec2(max(M.a, crack), crack * 0.4);`),

  fx('logocontours', 'Contours', 'LOGO', { density: 50, size: 1.2, glow: 30, chaos: 30, opacity: 100 }, `
    // Lines of equal distance from the outline, inside and outside, flowing outward.
    vec2 m = markUV(p);
    float d = markDist(m);
    float v = d / (4.0 + (1.0 - u_density) * 10.0) - t * 1.5;
    float w = u_radius * 0.5 * u_dpr * u_scale;
    float line = 1.0 - smoothstep(w, w + 1.0, abs(fract(v - 0.5) - 0.5) / max(fwidth(v), 1e-4));
    ink_color = mix(vec3(0.94), u_color, step(markDistC(m, 1), markDistC(m, 2)));
    return vec2(line * markReach(max(d, 0.0)) * (0.4 + 0.6 * step(d, 0.0)), 0.0);`),

  fx('logotiles', 'Tile flip', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    float ph = fract(t * 0.12);
    float tile = markSize() / (8.0 + u_density * 10.0);
    vec2 id = floor(p / tile);
    vec2 local = fract(p / tile) - 0.5;
    float delay = (id.x + id.y) * 0.015 + hash(id) * 0.1 * u_chaos;
    float flip = clamp((ph - 0.3 - delay) * 4.0, 0.0, 1.0) - clamp((ph - 0.85 - delay * 0.3) * 6.0, 0.0, 1.0);
    float c = cos(flip * 3.1416);
    vec2 l = vec2(local.x / max(abs(c), 0.02), local.y);
    float inTile = step(abs(l.x), 0.46) * step(abs(l.y), 0.46);
    vec4 M = markTex(markUV((id + 0.5 + l) * tile), 0.0);
    float front = step(c, 0.0);
    float back = markTex(markUV((id + 0.5) * tile), 2.0).a;
    ink_color = front > 0.5 ? markInk(M) * (0.6 + 0.4 * abs(c)) : u_color * (0.5 + 0.5 * abs(c));
    return vec2(inTile * (front > 0.5 ? M.a : back * 0.5 * step(0.05, back)), 0.0);`),

  fx('logorain', 'Code rain', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    vec2 m = markUV(p);
    float shape = markTex(m, 1.0).a;
    float gp = max(1.0, markSize() / 180.0);
    vec2 g = floor(p / gp);
    float col = floor(g.x / 5.0);
    float h = hash(vec2(col, 1.0));
    float yrow = g.y / 7.0 - t * (4.0 + h * 10.0) * (1.0 + u_chaos);
    float row = floor(yrow);
    float f = fract((row + h * 100.0) / (6.0 + h * 10.0));
    float gl = glyph(int(hash(vec2(col, row) + floor(t * (1.0 + h * 3.0))) * 15.99), vec2(mod(g.x, 5.0), floor(fract(yrow) * 7.0)));
    ink_color = markInk(markTex(m, 1.0));
    return vec2(gl * (0.25 + 0.75 * pow(f, 2.0)) * shape + shape * 0.08, gl * step(0.95, f) * shape * 0.5);`),

  fx('logocoin', 'Coin spin', 'LOGO', { density: 50, size: 1.5, glow: 30, chaos: 30, opacity: 100 }, `
    float c = cos(t * 1.2);
    vec2 m = markUV(vec2(p.x / max(abs(c), 0.02), p.y));
    if (c < 0.0) m.x = 1.0 - m.x;
    vec4 M = markTex(m, 0.0);
    float shade = 0.45 + 0.55 * abs(c);
    float glint = exp(-pow((abs(c) - 0.98) * 60.0, 2.0)) * step(0.0, c);
    ink_color = mix(markInk(M) * shade, vec3(1.0), glint * 0.6);
    return vec2(M.a, glint * M.a * 0.5);`),

  // Wordmark: the horizontal logo, every part animated on its own.
  fx('wordtype', 'Type in', 'WORDMARK', { density: 50, size: 1.5, glow: 30, chaos: 30, opacity: 100 }, `
    float ph = fract(t * 0.1);
    float n = smoothstep(0.02, 0.6, ph) * 9.0;
    float fadeOut = 1.0 - smoothstep(0.88, 0.97, ph);
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 8; i++) {
      float fi = float(i);
      float order = i < 2 ? 0.0 : fi - 1.0;
      float on = clamp((n - order) * 3.0, 0.0, 1.0);
      over(acc, wordInk(i), wordPart(i, p, vec2(0.0, (1.0 - on) * 8.0), 1.0, 0.0, 0.0) * on * fadeOut);
    }
    float next = clamp(floor(n) + 1.0, 2.0, 7.0);
    vec2 piv = wordPivot(int(next));
    float H = wordBox() * 0.25 * 0.42;
    float cursorX = piv.x - wordBox() * 0.06 + (n >= 7.99 ? wordBox() * 0.13 : 0.0);
    float cursor = step(abs(p.x - cursorX), max(1.0, wordBox() * 0.004)) * step(abs(p.y - piv.y), H) * step(0.5, fract(t * 1.5)) * step(0.5, n) * fadeOut;
    over(acc, u_color, cursor);
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, 0.0);`),

  fx('worddrop', 'Drop in', 'WORDMARK', { density: 50, size: 1.5, glow: 30, chaos: 30, opacity: 100 }, `
    float ph = fract(t * 0.1);
    float H = wordBox() * 0.25;
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 8; i++) {
      float fi = float(i);
      float d = fi * 0.05 * (1.0 + u_chaos * 0.5);
      float local = clamp((ph - 0.04 - d) / 0.22, 0.0, 1.0);
      float y = -(1.0 - easeOutBounce(local)) * H * 1.2 + pow(max(ph - 0.82 - d * 0.3, 0.0) * 5.0, 2.0) * H;
      over(acc, wordInk(i), wordPart(i, p, vec2(0.0, y), 1.0, (1.0 - local) * 0.4 * (hash1(fi) - 0.5), 0.0) * step(0.001, local));
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, 0.0);`),

  fx('wordwave', 'Wave', 'WORDMARK', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    float H = wordBox() * 0.25;
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 8; i++) {
      float fi = float(i);
      float s = sin(t * 3.0 - fi * 0.6);
      over(acc, wordInk(i), wordPart(i, p, vec2(0.0, s * H * 0.1 * (0.5 + u_chaos)), 1.0 + 0.04 * s, s * 0.05 * u_chaos, 0.0));
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, 0.0);`),

  fx('wordpop', 'Pop', 'WORDMARK', { density: 50, size: 1.5, glow: 30, chaos: 30, opacity: 100 }, `
    float ph = fract(t * 0.1);
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 8; i++) {
      float fi = float(i);
      float local = clamp((ph - 0.04 - fi * 0.045) / 0.18, 0.0, 1.0);
      float outro = clamp((ph - 0.82 - fi * 0.015) / 0.1, 0.0, 1.0);
      float sc = max(easeOutBack(local) * (1.0 - outro), 0.0);
      over(acc, wordInk(i), wordPart(i, p, vec2(0.0), sc, (1.0 - local) * 0.6 * u_chaos, 0.0) * step(0.01, sc));
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, 0.0);`),

  fx('wordglitch', 'Glitch type', 'WORDMARK', { density: 50, size: 1.5, glow: 30, chaos: 50, opacity: 100 }, `
    float beat = floor(t * 8.0);
    float on = step(0.6 - u_chaos * 0.3, hash(vec2(beat, 1.0)));
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 8; i++) {
      float fi = float(i);
      float hit = on * step(0.6, hash(vec2(beat, fi)));
      vec2 off = vec2((hash(vec2(beat, fi + 9.0)) - 0.5) * wordBox() * 0.04, (hash(vec2(beat, fi + 4.0)) - 0.5) * wordBox() * 0.01) * hit;
      float split = wordBox() * 0.004 * (1.0 + 3.0 * hit);
      float aR = wordPart(i, p, off + vec2(split, 0.0), 1.0, 0.0, 0.0), aG = wordPart(i, p, off, 1.0, 0.0, 0.0), aB = wordPart(i, p, off - vec2(split, 0.0), 1.0, 0.0, 0.0);
      float a = max(aR, max(aG, aB));
      vec3 base = hit > 0.5 && hash(vec2(beat, fi + 2.0)) > 0.7 ? mix(u_color, vec3(0.94), WORD_RED[i]) : wordInk(i);
      over(acc, vec3(aR, aG, aB) / max(a, 1e-3) * base, a * (0.85 + 0.15 * step(0.5, fract(p.y / 3.0))));
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, on * 0.1);`),

  fx('wordscan', 'ASCII to logo', 'WORDMARK', { density: 50, size: 1.5, glow: 50, chaos: 30, opacity: 100 }, `
    float ph = fract(t * 0.12);
    float scanX = mix(-0.55, 0.55, smoothstep(0.08, 0.85, ph)) * wordBox();
    float cw = wordBox() / 150.0;
    vec2 cid = floor(p / vec2(cw, cw * 1.5));
    vec2 cc = (cid + 0.5) * vec2(cw, cw * 1.5);
    float cov = 0.0, cvec = 0.0;
    vec3 ccol = vec3(0.94), vcol = vec3(0.94);
    for (int i = 0; i < 8; i++) {
      float a = wordPart(i, cc, vec2(0.0), 1.0, 0.0, 1.0);
      if (a > cov) { cov = a; ccol = wordInk(i); }
      float v = wordPart(i, p, vec2(0.0), 1.0, 0.0, 0.0);
      if (v > cvec) { cvec = v; vcol = wordInk(i); }
    }
    float lvl = floor(min(5.0, cov * 4.0 + hash(cid + floor(t * 6.0) * u_chaos)));
    float asc = cov < 0.12 ? 0.0 : asciiGlyph(int(lvl), floor(fract(p / vec2(cw, cw * 1.5)) * vec2(4.0, 6.0)));
    float left = step(p.x, scanX);
    float H = wordBox() * 0.125;
    float scan = fill(abs(p.x - scanX), 1.0) * step(abs(p.y), H * 0.8) * step(0.06, ph) * step(ph, 0.88);
    float glow = 0.0;
    for (int i = 0; i < 8; i++) glow = max(glow, wordPart(i, p, vec2(0.0), 1.0, 0.0, 3.0));
    glow *= smoothstep(0.75, 0.95, ph) * u_glow;
    float ink = mix(asc, cvec, left) + glow;
    ink_color = mix(left > 0.5 ? vcol : ccol, u_color, step(ink, scan));
    return vec2(ink * smoothstep(1.0, 0.94, ph) + scan, scan * 0.6 + glow * 0.3);`),

  fx('wordneon', 'Neon sign', 'WORDMARK', { density: 50, size: 1.5, glow: 70, chaos: 40, opacity: 100 }, `
    float ph = fract(t * 0.08);
    vec4 acc = vec4(0.0);
    float hot = 0.0;
    for (int i = 0; i < 8; i++) {
      float fi = float(i);
      float warm = smoothstep(0.05 + fi * 0.05, 0.25 + fi * 0.05, ph) * (1.0 - smoothstep(0.92, 0.98, ph));
      float lit = step(hash(vec2(fi, floor(t * (10.0 + u_chaos * 10.0)))), warm) * warm;
      float d = wordPartDist(i, p, vec2(0.0), 1.0, 0.0);
      float edge = fill(abs(d), u_radius * 0.5);
      float glow = exp(-abs(d) / (5.0 + 12.0 * u_glow)) * wordReach(d) * u_glow * 0.6;
      over(acc, wordInk(i), max(edge * (0.25 + 0.75 * lit), (glow + fill(d, 0.0) * 0.12) * lit));
      hot = max(hot, edge * lit * 0.5);
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  fx('wordslide', 'Slide in', 'WORDMARK', { density: 50, size: 1.5, glow: 30, chaos: 30, opacity: 100 }, `
    float ph = fract(t * 0.1);
    float inT = smoothstep(0.05, 0.4, ph);
    float outT = smoothstep(0.82, 0.97, ph);
    float W = wordBox();
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 8; i++) {
      float fi = float(i);
      float e = easeOutBack(clamp(inT * 1.3 - fi * 0.04, 0.0, 1.0));
      vec2 off = vec2(0.0);
      float sc = 1.0, ang = 0.0;
      if (i < 2) { sc = max(e, 0.0); ang = (1.0 - e) * 3.1416 * (1.0 + u_chaos); }
      else if (i < 5) off.x = -(1.0 - e) * W * 0.6;
      else off.x = (1.0 - e) * W * 0.6;
      off.y += outT * outT * W * 0.15 * (mod(fi, 2.0) * 2.0 - 1.0);
      over(acc, wordInk(i), wordPart(i, p, off, sc, ang, 0.0) * (1.0 - outT) * step(0.001, e));
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, 0.0);`),

  fx('wordshine', 'Logo shine', 'WORDMARK', { density: 50, size: 1.5, glow: 30, chaos: 30, opacity: 100 }, `
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 8; i++) over(acc, wordInk(i), wordPart(i, p, vec2(0.0), 1.0, 0.0, 0.0));
    vec2 w = wordUV(p);
    float band = exp(-pow((dot(w, vec2(0.25, 0.75)) - (fract(t * 0.2) * 1.6 - 0.3)) * (10.0 - u_chaos * 5.0), 2.0));
    ink_color = mix(acc.rgb / max(acc.a, 1e-4), vec3(1.0), band * 0.85);
    return vec2(acc.a, band * acc.a * 0.6);`),

  fx('wordbars', 'Equalizer', 'WORDMARK', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 100 }, `
    float H = wordBox() * 0.25;
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 8; i++) {
      float fi = float(i);
      float sy = 0.55 + 0.45 * pow(0.5 + 0.5 * sin(t * (4.0 + fi * 0.7) + fi * 1.3), 2.0) * (0.6 + 0.4 * u_chaos);
      vec2 piv = wordPivot(i);
      vec2 base = vec2(piv.x, piv.y + H * 0.2);
      vec2 q = vec2(p.x, base.y + (p.y - base.y) / sy);
      over(acc, wordInk(i), wordMask(i, wordUV(q), 0.0));
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, 0.0);`),

  // Gradients: ink, mesh and silk family.
  fx('inkbloom', 'Ink bloom', 'INK', { density: 50, size: 1.5, glow: 30, chaos: 50, opacity: 85 }, `
    vec2 a = vec2(aspect(), 1.0);
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 4; i++) {
      float fi = float(i);
      float period = 6.0 + fi * 1.3;
      float tt = (t + fi * 2.1) / period;
      float life = fract(tt);
      vec2 c = vec2(hash1(fi + floor(tt) * 5.0) * a.x, 0.2 + 0.6 * hash1(fi + floor(tt) * 9.0 + 2.0));
      vec2 q = uv * a - c;
      float r = sqrt(life) * (0.25 + 0.15 * hash1(fi + 4.0));
      float d = length(q) + (fbm(q * 6.0 + fi * 3.0 + t * 0.05) - 0.5) * r * (0.8 + u_chaos);
      over(acc, shade(fi * 0.05 - 0.05), smoothstep(r, r * 0.55, d) * pow(1.0 - life, 0.7) * 0.75);
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a + deband(), 0.0);`),

  fx('marble', 'Marble flow', 'FLUID', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    vec2 q = p * 0.0025;
    for (int i = 0; i < 3; i++) q += (0.5 + u_chaos * 0.3) * vec2(sin(q.y * 2.0 + t * 0.2 + float(i)), cos(q.x * 2.0 - t * 0.17 + float(i) * 1.3));
    float v = 0.5 + 0.5 * sin(q.x * 3.0 + fbm(q) * 2.0);
    ink_color = mix(u_color, shade(0.1), v);
    return vec2(0.35 + 0.55 * v + deband(), pow(v, 12.0) * 0.3);`),

  fx('meshdrift', 'Mesh drift', 'MESH', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    vec2 a = vec2(aspect(), 1.0);
    vec3 col = vec3(0.0);
    float den = 0.0, lum = 0.0;
    for (int i = 0; i < 6; i++) {
      float fi = float(i);
      vec2 c = vec2(a.x * (0.5 + 0.48 * sin(t * (0.17 + 0.04 * fi) + fi * 1.9)), 0.5 + 0.48 * cos(t * (0.13 + 0.035 * fi) + fi * 2.7));
      float w = 1.0 / (0.015 + pow(length(uv * a - c), 2.0 + u_chaos));
      col += shade((fi - 2.5) * 0.04) * w;
      lum += (0.3 + 0.7 * hash1(fi + 3.0)) * w;
      den += w;
    }
    ink_color = col / den;
    return vec2(0.25 + 0.7 * lum / den + deband(), 0.0);`),

  fx('silkribbons', 'Silk ribbons', 'SILK', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    vec4 acc = vec4(0.0);
    for (int k = 0; k < 3; k++) {
      float fk = float(k);
      vec2 q = rot(fk * 1.1 + t * 0.03) * p * (0.003 + fk * 0.001);
      for (int i = 0; i < 3; i++) q += 0.3 * vec2(sin(q.y * 1.6 + t * (0.25 + fk * 0.05) + fk), cos(q.x * 1.4 - t * 0.2 + fk * 2.0));
      float v = pow(0.5 + 0.5 * sin(q.x * 2.2 + q.y * 1.1), 2.0 + u_chaos * 3.0);
      over(acc, shade(fk * 0.04), v * 0.55);
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a + deband(), pow(acc.a, 6.0) * 0.3);`),

  fx('smokesilk', 'Smoke silk', 'SILK', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 80, color: '#e7dfce' }, `
    vec2 q = vec2(p.x * 0.004, p.y * 0.0025 + t * 0.12);
    for (int i = 0; i < 3; i++) q.x += 0.35 * sin(q.y * 2.3 + t * 0.2 + float(i) * 1.7 + fbm(q * 0.8) * (1.0 + u_chaos));
    float v = pow(0.5 + 0.5 * sin(q.x * 6.0), 3.0) * (0.3 + 0.7 * uv.y);
    ink_color = shade(q.x * 0.02);
    return vec2(v * 0.85 + deband(), pow(v, 8.0) * 0.4);`),

  fx('watercolor', 'Watercolor', 'PIGMENT', { density: 50, size: 1.5, glow: 0, chaos: 40, opacity: 85 }, `
    vec4 acc = vec4(0.0);
    for (int k = 0; k < 3; k++) {
      float fk = float(k);
      vec2 q = p * (0.003 + fk * 0.0008) + vec2(fk * 3.7, t * 0.03 * (1.0 + fk * 0.3));
      float f = fbm(q + fbm(q * 2.0 + t * 0.02) * 0.6);
      float th = 0.5 + fk * 0.05;
      float pool = smoothstep(th, th + 0.08, f);
      float rim = exp(-pow((f - th - 0.01) * 40.0, 2.0)) * (0.4 + u_chaos * 0.4);
      over(acc, shade(fk * 0.06 - 0.05) * (1.0 - rim * 0.4), clamp(pool * 0.35 + rim, 0.0, 1.0));
    }
    float paper = 0.92 + 0.08 * noise(p * 0.6);
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a * paper + deband(), 0.0);`),

  fx('velvet', 'Velvet', 'FOLDS', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    vec2 q = p * 0.004;
    q += 0.6 * vec2(fbm(q + t * 0.05), fbm(q + 4.0 - t * 0.04)) * (1.0 + u_chaos);
    float fold = 0.5 + 0.5 * sin(q.x * 4.0 + q.y * 2.0);
    float sheen = pow(1.0 - abs(fold * 2.0 - 1.0), 6.0);
    ink_color = mix(u_color * (0.35 + 0.65 * fold), mix(u_color, vec3(1.0), 0.5), sheen * 0.6);
    return vec2(0.3 + 0.6 * fold + deband(), sheen * 0.25);`),

  fx('inkswirl', 'Ink swirl', 'INK', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    float r = length(p) + 1.0;
    float swirl = (2.0 + u_chaos * 3.0) * 120.0 / (r + 60.0) + t * 0.3;
    vec2 q = rot(swirl) * p * 0.004;
    float v = fbm(q * 2.0 + fbm(q * 3.0 - t * 0.05));
    ink_color = shade(v * 0.15 - 0.05);
    return vec2(smoothstep(0.35, 0.8, v) * 0.9 + deband(), smoothstep(0.75, 0.9, v) * 0.2);`),

  fx('dye', 'Dye', 'INK', { density: 50, size: 1.5, glow: 30, chaos: 50, opacity: 85 }, `
    vec2 q = p * 0.003;
    vec2 w = vec2(fbm(q + vec2(t * 0.06, 0.0)), fbm(q + vec2(3.1, -t * 0.05))) - 0.5;
    vec2 s = uv + w * (0.4 + u_chaos * 0.5);
    float left = smoothstep(0.65, 0.0, s.x + 0.15 * sin(s.y * 4.0 + t * 0.3));
    float right = smoothstep(0.35, 1.0, s.x - 0.15 * sin(s.y * 3.0 - t * 0.25));
    ink_color = (u_color * left + shade(0.15) * right) / max(left + right, 1e-3);
    return vec2(clamp(left + right, 0.0, 1.0) * (0.55 + 0.35 * fbm(s * 6.0)) + deband(), 0.0);`),

  fx('satin', 'Satin', 'SILK', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    vec2 q = rot(0.6) * p * 0.003;
    float wave = q.y * 3.0 + sin(q.x * 2.0 + t * 0.4) * (0.8 + u_chaos) + 0.4 * sin(q.x * 5.0 - t * 0.3);
    float v = 0.5 + 0.5 * sin(wave);
    float hl = pow(v, 16.0);
    ink_color = mix(shade(v * 0.05), vec3(1.0), hl * 0.5);
    return vec2(0.2 + 0.7 * v + deband(), hl * 0.4);`),

  fx('petals', 'Petals', 'SOFT SHAPES', { density: 50, size: 1.5, glow: 30, chaos: 40, opacity: 85 }, `
    float R0 = min(u_res.x, u_res.y) / u_dpr * 0.5;
    vec4 acc = vec4(0.0);
    for (int i = 0; i < 7; i++) {
      float fi = float(i);
      vec2 q = rot(fi * 0.8976 + t * 0.08 * (1.0 + u_chaos)) * p;
      float d = length((q - vec2(R0 * 0.35, 0.0)) / vec2(R0 * 0.45, R0 * 0.18));
      over(acc, shade(fi * 0.025 - 0.08), smoothstep(1.0, 0.2, d) * 0.35);
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a + deband(), 0.0);`),

  fx('flowmesh', 'Flow mesh', 'MESH', { density: 50, size: 1.5, glow: 30, chaos: 50, opacity: 85 }, `
    vec2 a = vec2(aspect(), 1.0);
    vec2 s = uv * a + (vec2(fbm(uv * 3.0 + t * 0.07), fbm(uv * 3.0 + 5.0 - t * 0.06)) - 0.5) * (0.5 + u_chaos * 0.6);
    vec3 col = vec3(0.0);
    float den = 0.0, lum = 0.0;
    for (int i = 0; i < 5; i++) {
      float fi = float(i);
      vec2 c = vec2(a.x * (0.15 + 0.7 * hash1(fi)), 0.15 + 0.7 * hash1(fi + 7.0));
      float w = 1.0 / (0.01 + pow(length(s - c), 2.5));
      col += shade((fi - 2.0) * 0.05) * w;
      lum += (0.25 + 0.75 * hash1(fi + 3.0)) * w;
      den += w;
    }
    ink_color = col / den;
    return vec2(0.2 + 0.75 * lum / den + deband(), 0.0);`),

  // RedLnx's ToneFingerprintRadar ('web'): axis 0 up, clockwise, value 0.5 on the dashed neutral
  // ring. Values and labels come from the settings; MotionOverlay morphs between profiles.
  fx('fingerprint', 'Tone fingerprint', 'RADAR CHART', {
    density: 40, size: 1.6, glow: 30, chaos: 15, speed: 30, opacity: 100,
    // A sample style: +0.53 EV, +28, -18, +30, +37, +28, +8, -3, +67 on RedLnx's slider ranges.
    values: [0.553, 0.64, 0.41, 0.65, 0.685, 0.64, 0.54, 0.485, 0.723],
    labels: ['EXPO', 'CONT', 'HIGH', 'SHAD', 'CLAR', 'TEXT', 'VIBR', 'SATU', 'SHAR'],
  }, `
    int N = u_count >= 3 ? u_count : 9;
    float n = float(N), TAU = 6.2831853;
    float sector = TAU / n, apo = cos(sector * 0.5);
    float R = min(u_res.x, u_res.y) / u_dpr / u_scale * 0.35;
    float hw = 0.5 * u_radius / 1.6, wd = u_radius / 1.6, rd = 1.9 * u_radius;
    vec3 cBorder = vec3(0.302), cMuted = vec3(0.502, 0.502, 0.522), cBright = vec3(0.94);
    vec4 acc = vec4(0.0);
    float hot = 0.0;
    float th = mod(atan(p.x, -p.y), TAU);
    // A slow beam: the grid and the fill brighten behind it, each vertex pings as it passes.
    // MotionOverlay holds t at 0 while the data arrives; the loop fades in from there, beam at EXPO.
    float live = smoothstep(0.0, 0.5, t);
    float sweep = mod(t * 0.9, TAU);
    float trail = exp(-mod(sweep - th, TAU) * 1.6) * live;
    {
      // Concentric rings on the polygon (h = 1 on the outer one), spokes, dashed neutral ring.
      float b = (floor(th / sector) + 0.5) * sector;
      float h = dot(p, clockDir(b)) / (R * apo);
      float rings = 2.0 + floor(u_density * 6.0 + 0.5);
      float dRing = abs(h * rings - clamp(floor(h * rings + 0.5), 1.0, rings)) / rings * R * apo;
      float ka = floor(th / sector + 0.5);
      float dSpoke = seg(p, vec2(0.0), clockDir(ka * sector) * R);
      float lit = 0.55 + 0.45 * trail;
      over(acc, cBorder, max(fill(dRing, hw), fill(dSpoke, hw)) * lit);
      float m = abs(mod(dot(p, vec2(cos(b), sin(b))) + t * 2.0, 6.0) - 3.0);
      over(acc, cMuted, fill(abs(h - 0.5) * R * apo, hw) * smoothstep(1.5 - px, 1.5 + px, m) * (0.7 + 0.3 * trail));
    }
    // Optional baseline ("as trained") ghost polygon drawn under the live shape.
    if (u_ghostCount >= 3) {
      float gd2 = 1e20, gsgn = 1.0, gdots = 0.0;
      vec2 gvj = clockDir((n - 1.0) * sector) * R * max(ghostValue(N - 1), 0.015);
      for (int i = 0; i < ${MAX_AXES}; i++) {
        if (i >= N) break;
        vec2 gvi = clockDir(float(i) * sector) * R * max(ghostValue(i), 0.015);
        vec2 ge = gvj - gvi, gw = p - gvi;
        vec2 gq = gw - ge * clamp(dot(gw, ge) / dot(ge, ge), 0.0, 1.0);
        gd2 = min(gd2, dot(gq, gq));
        bvec3 gc = bvec3(p.y >= gvi.y, p.y < gvj.y, ge.x * gw.y > ge.y * gw.x);
        if (all(gc) || all(not(gc))) gsgn = -gsgn;
        gdots = max(gdots, fill(length(p - gvi), rd * 0.75));
        gvj = gvi;
      }
      float gdp = gsgn * sqrt(gd2);
      float gInside = fill(gdp, 0.0);
      over(acc, cBright, gInside * 0.07);
      over(acc, cBright, fill(abs(gdp), wd * 0.85) * 0.34);
      over(acc, cBright, gdots * 0.38);
    }
    // Data polygon: distance and inside test over every edge, vertex dots and pings on the way.
    float d2 = 1e20, sgn = 1.0, dots = 0.0, pings = 0.0;
    float wob = u_chaos * 0.03 * live;
    vec2 vj = clockDir((n - 1.0) * sector) * R * max(dataValue(N - 1) + wob * sin(t * 1.1 + (n - 1.0) * 2.3), 0.015);
    for (int i = 0; i < ${MAX_AXES}; i++) {
      if (i >= N) break;
      float fi = float(i);
      vec2 vi = clockDir(fi * sector) * R * max(dataValue(i) + wob * sin(t * 1.1 + fi * 2.3), 0.015);
      vec2 e = vj - vi, w = p - vi;
      vec2 q = w - e * clamp(dot(w, e) / dot(e, e), 0.0, 1.0);
      d2 = min(d2, dot(q, q));
      bvec3 c = bvec3(p.y >= vi.y, p.y < vj.y, e.x * w.y > e.y * w.x);
      if (all(c) || all(not(c))) sgn = -sgn;
      float dv = length(p - vi);
      float age = mod(sweep - fi * sector, TAU) / 0.9;
      dots = max(dots, fill(dv, rd));
      hot = max(hot, fill(dv, rd) * exp(-age * 2.5) * 0.7 * live);
      pings = max(pings, fill(abs(dv - rd * (1.2 + age * 5.0)), 0.6) * exp(-age * 3.0) * live);
      vj = vi;
    }
    float dp = sgn * sqrt(d2);
    float inside = fill(dp, 0.0);
    over(acc, u_color, inside * (0.12 + 0.18 * exp(dp / (R * 0.12)) + 0.1 * trail));
    over(acc, u_color, (1.0 - inside) * u_glow * 0.5 * exp(-max(dp, 0.0) / (R * 0.04 + 2.0)));
    over(acc, u_color, fill(abs(dp), wd));
    over(acc, u_color, pings * 0.6);
    over(acc, u_color, dots);
    {
      // Labels in the 5x7 font, upright whatever the angle, on whole device pixels.
      vec2 frag = vec2(gl_FragCoord.x, u_res.y - gl_FragCoord.y);
      float cell = max(1.0, floor(R * u_scale * u_dpr * 0.013 + 0.5));
      for (int i = 0; i < ${MAX_AXES}; i++) {
        if (i >= N) break;
        int lab = i < u_count ? u_labels[i] : 0;
        int len = labelLength(lab);
        if (len == 0) continue;
        vec2 dir = rot(-u_angle) * clockDir(float(i) * sector);
        vec2 hb = vec2(float(len * 6 - 1), 7.0) * cell * 0.5;
        vec2 centre = dir * R * 1.1 * u_scale * u_dpr + 0.5 * u_res + dir * (abs(dir.x) * hb.x + abs(dir.y) * hb.y);
        vec2 g = floor((frag - floor(centre - hb + 0.5)) / cell);
        if (g.x < 0.0 || g.y < 0.0 || g.x >= float(len * 6) || g.y >= 7.0) continue;
        int ci = int(g.x) / 6;
        float age = mod(sweep - float(i) * sector, TAU) / 0.9;
        over(acc, mix(cMuted, cBright, exp(-age * 2.0) * 0.7 * live), char5x7(labelChar(lab, ci), vec2(g.x - float(ci * 6), g.y)));
      }
    }
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  fx('dialarrival', 'Arrival', 'HERO CLOCK', { size: 1.6, glow: 40, opacity: 100 }, `${DIAL_SETUP}
    // The page's own arrival: hands from -140 degrees to rest in 3 s on RedLnx's ease-out (about
    // a quintic), replayed every 8 s. Two red afterimages trail them while they move.
    float ph = mod(T, 8.0);
    float show = smoothstep(0.0, 0.25, ph) * (1.0 - smoothstep(7.3, 8.0, ph));
    ${DIAL_FACE('0.6')}
    for (int k = 2; k >= 0; k--) {
      float fk = float(k);
      float e = 1.0 - pow(1.0 - clamp((ph - fk * 0.07) / 3.0, 0.0, 1.0), 5.0);
      float a = radians(-140.0) * (1.0 - e);
      float d = min(${DIAL_HAND('a', '10.0')}, ${DIAL_HAND('a + 2.0893', '8.06')});
      if (k == 0) over(acc, cMuted, fill(d, hw) * show * 0.9);
      else over(acc, u_color, fill(d, hw) * show * u_glow * (1.0 - e) * 0.6 / fk);
    }
    ${DIAL_PIVOT}
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  fx('dialback', 'Given back', 'REWIND', { size: 1.6, glow: 40, opacity: 100 }, `${DIAL_SETUP}
    // Time handed back: the minute hand ticks a minute anticlockwise every second with a small
    // mechanical overshoot, the hour hand follows, the minute just returned glows red.
    float f = fract(T);
    float moved = easeOutBack(clamp(f / 0.28, 0.0, 1.0));
    float back = floor(T) + moved;
    float aM = -radians(6.0) * back, aH = 2.0893 - radians(0.5) * back;
    ${DIAL_FACE('0.6')}
    float da = mod(ang - aM, TAU);
    float wedge = clamp(min(da, radians(6.0) * moved - da) * rr / px * 0.5 + 0.5, 0.0, 1.0) * fill(rr, 16.0 * u);
    over(acc, u_color, wedge * pow(1.0 - f, 2.0) * (0.12 + 0.3 * u_glow));
    over(acc, cMuted, fill(min(${DIAL_HAND('aM', '10.0')}, ${DIAL_HAND('aH', '8.06')}), hw) * 0.9);
    ${DIAL_PIVOT}
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  fx('dialstation', 'Station', 'STOP TO GO', { size: 1.6, glow: 30, opacity: 100 }, `${DIAL_SETUP}
    // Swiss railway stop-to-go: the red seconds hand sweeps a turn in 97% of the cycle, waits at
    // twelve, and the minute hand jumps a minute when it gets there.
    float C = 12.0, ph = mod(T, C);
    float aS = TAU * min(ph / (0.97 * C), 1.0);
    float mins = 8.0 + floor(T / C) + easeOutBack(clamp((ph - 0.97 * C) / 0.25, 0.0, 1.0));
    float aM = radians(6.0) * mins, aH = radians(300.0) + radians(0.5) * mins;
    ${DIAL_FACE('0.6')}
    float km = floor(ang / radians(6.0) + 0.5);
    over(acc, cMuted, fill(length(p - clockDir(km * radians(6.0)) * 17.5 * u), hw * 0.8) * step(0.5, mod(km, 15.0)) * 0.55);
    over(acc, cMuted, fill(${DIAL_HAND('aH', '7.0')}, hw * 1.7) * 0.9);
    over(acc, cMuted, fill(${DIAL_HAND('aM', '11.5')}, hw * 1.2) * 0.9);
    float disc = length(p - clockDir(aS) * 12.5 * u);
    float sec = max(fill(seg(p, -clockDir(aS) * 3.5 * u, clockDir(aS) * 12.0 * u), hw * 0.75), fill(disc, 1.35 * u));
    over(acc, u_color, (1.0 - sec) * u_glow * 0.35 * exp(-max(disc - 1.35 * u, 0.0) / (1.5 * u)));
    over(acc, u_color, sec);
    hot = fill(disc, 1.35 * u) * step(0.97 * C, ph) * exp(-(ph - 0.97 * C) * 3.0) * 0.5;
    over(acc, u_color, fill(rr, 1.1 * u));
    ${DIAL_PIVOT}
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  fx('dialorbit', 'Orbit', 'RIM TRACE', { size: 1.6, glow: 45, opacity: 100 }, `${DIAL_SETUP}
    // A red mark runs the rim a quarter at a time, easing at each tick, its trace fading behind;
    // each tick brightens as it passes.
    float qt = T / 2.2, f = fract(qt);
    float head = (floor(qt) + mix(f, f * f * (3.0 - 2.0 * f), 0.75)) * 1.5708;
    float trace = exp(-mod(head - ang, TAU) * 1.8);
    // The glow also leads the mark by a few degrees, so it has no hard edge at the head.
    float lead = max(trace, exp(-mod(ang - head, TAU) * 14.0));
    float rim = fill(abs(rr - 19.0 * u), hw);
    ${DIAL_FACE('0.5')}
    over(acc, u_color, rim * trace);
    over(acc, u_color, (1.0 - rim) * lead * u_glow * 0.45 * exp(-abs(rr - 19.0 * u) / (2.5 * u)));
    float kq = floor(ang / 1.5708 + 0.5);
    over(acc, cBright, fill(ticks, hw) * exp(-mod(head - kq * 1.5708, TAU) * 2.0) * 0.8);
    float hd = length(p - clockDir(head) * 19.0 * u);
    over(acc, u_color, fill(hd, hw * 2.8));
    hot = fill(hd, hw * 1.4) * 0.5;
    ${DIAL_PIVOT}
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  fx('dialminutes', 'Minute ring', 'AFTERGLOW', { size: 1.6, glow: 40, opacity: 100 }, `${DIAL_SETUP}
    // Sixty dots in place of the rim, lit red by a thin sweeping hand and fading like phosphor.
    float aS = mod(T * 0.6283, TAU);
    float k = floor(ang / radians(6.0) + 0.5), ak = k * radians(6.0);
    float dotA = fill(length(p - clockDir(ak) * 19.0 * u), hw * (mod(k, 15.0) < 0.5 ? 2.2 : 1.3));
    float since = mod(aS - ak, TAU);
    over(acc, cMuted, dotA * 0.5);
    over(acc, u_color, dotA * exp(-since * 0.9));
    hot = dotA * exp(-since * 8.0) * 0.6;
    over(acc, cMuted, fill(ticks, hw) * 0.6);
    over(acc, u_color, fill(rr, 17.0 * u) * exp(-mod(aS - ang, TAU) * 5.0) * u_glow * 0.25);
    over(acc, u_color, fill(${DIAL_HAND('aS', '17.0')}, hw * 0.6));
    ${DIAL_PIVOT}
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  fx('zerosignal', 'Signal collapse', 'ZERO SIGNAL', { size: 1.2, glow: 30, opacity: 100 }, `${ZERO_STRIP}
    // The card's replay: a damped wave folds into the core in 1.65 s, the core lights at 65-80%
    // of 2.1 s and a ring leaves it four times wider; the flat guide rests until 4.5 s.
    float ph = mod(T, 4.5);
    float pr = clamp(ph / 1.65, 0.0, 1.0);
    float wf = max(234.0 * pow(1.0 - pr, 1.6) * sx, 1e-3), af = 14.0 * pow(1.0 - pr, 0.7) * sy;
    ${ZERO_TRACE((x) => `sin((${x} / wf + 0.5) * 31.416 - pr * 13.0) * pow(max(sin((${x} / wf + 0.5) * 3.1416), 0.0), 0.7) * af`)}
    float live = step(abs(p.x), wf * 0.5) * step(pr, 0.999);
    over(acc, u_color, fill(traceD, lw * 3.3) * 0.13 * live);
    over(acc, u_color, fill(traceD, lw) * live);
    float k = ph / 2.1;
    float core = k > 1.0 ? mix(0.85, 1.0, smoothstep(2.1, 2.6, ph)) : (k < 0.65 ? 0.15 : (k < 0.8 ? mix(0.15, 1.0, (k - 0.65) / 0.15) : mix(1.0, 0.85, (k - 0.8) / 0.2)));
    float ringA = k < 0.7 || k > 1.0 ? 0.0 : (k < 0.8 ? (k - 0.7) / 0.1 : (1.0 - k) / 0.2) * 0.7;
    float scl = 1.0 + 3.0 * clamp((k - 0.7) / 0.3, 0.0, 1.0);
    float rd = length(p);
    over(acc, u_color, fill(abs(rd - 3.0 * su * scl), lw * scl) * ringA);
    over(acc, u_color, (1.0 - fill(rd, rc)) * core * u_glow * 0.4 * exp(-max(rd - rc, 0.0) / (rc * 2.0)));
    over(acc, u_color, fill(rd, rc) * core);
    hot = fill(rd, rc) * smoothstep(0.85, 1.0, core) * 0.35;
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  fx('zeroabsorb', 'Absorb', 'NOTHING LEAVES', { size: 1.2, glow: 30, chaos: 40, opacity: 100 }, `${ZERO_STRIP}
    // Packets roll in from both ends and die out before the core: nothing crosses the middle.
    // The core rings each time one would have reached it.
    float halfW = 117.0 * sx, amp = 14.0 * sy;
    ${ZERO_TRACE((x) => `${ZERO_ENVELOPE(x)} * sin(${x} * 0.2 / su + sign(${x}) * 1.3 + T * 5.0 * (0.6 + u_chaos))`)}
    float env = ${ZERO_ENVELOPE('p.x')} / amp;
    float live = smoothstep(0.03, 0.25, env) * step(abs(p.x), halfW);
    over(acc, u_color, fill(traceD, lw * 3.3) * 0.13 * live);
    over(acc, u_color, fill(traceD, lw) * live);
    float age = fract(T * 0.32 + 0.21) / 0.32;
    float ringK = clamp(age / 0.7, 0.0, 1.0);
    float rd = length(p);
    over(acc, u_color, fill(abs(rd - 3.0 * su * (1.0 + 3.0 * ringK)), lw * (1.0 + 3.0 * ringK)) * 0.7 * (1.0 - ringK));
    over(acc, u_color, (1.0 - fill(rd, rc)) * u_glow * 0.4 * exp(-max(rd - rc, 0.0) / (rc * 2.0)));
    over(acc, u_color, fill(rd, rc));
    hot = fill(rd, rc) * exp(-age * 4.0) * 0.4;
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  fx('zeroslash', 'Slashed zero', 'ZERO GLYPH', { size: 1.6, glow: 30, opacity: 100 }, `${ZERO_GLYPH}
    // Pen-written every 6.5 s: oval from the top anticlockwise, slash, settle (scale 1.04 and
    // back, opacity 0.5 to 1), hold, fade. A faint copy stays as a guide.
    float ph = mod(T, 6.5);
    float tr = 1.0 - pow(1.0 - clamp(ph / 1.2, 0.0, 1.0), 3.0);
    float sl = 1.0 - pow(1.0 - clamp((ph - 1.1) / 0.35, 0.0, 1.0), 2.0);
    float bump = 1.0 + 0.04 * sin(3.1416 * clamp((ph - 1.45) / 0.65, 0.0, 1.0));
    float op = mix(0.5, 1.0, smoothstep(1.3, 1.75, ph)) * (1.0 - smoothstep(5.6, 6.4, ph));
    vec2 q = p / bump;
    vec2 dz = sdZero(q, w, h);
    vec2 sa = vec2(0.62 * w, -0.78 * h), sb = vec2(-0.62 * w, 0.78 * h);
    over(acc, cMuted, fill(min(dz.x, dz.y), sw) * 0.12);
    float d = 1e4;
    if (tr > 0.0) d = min(min(zeroAlong(q, w, h) <= tr ? dz.x : 1e4, length(q - vec2(0.0, -h))), length(q - zeroPoint(tr, w, h)));
    if (sl > 0.0) d = min(d, seg(q, sa, mix(sa, sb, sl)));
    over(acc, cBright, fill(d, sw) * op);
    vec2 pen = ph < 1.1 ? zeroPoint(tr, w, h) : mix(sa, sb, sl);
    float pd = length(q - pen);
    float writing = step(0.02, ph) * (1.0 - smoothstep(1.4, 1.6, ph));
    over(acc, u_color, (1.0 - fill(pd, sw * 1.15)) * writing * u_glow * 0.5 * exp(-max(pd - sw, 0.0) / (sw * 1.5)));
    over(acc, u_color, fill(pd, sw * 1.15) * writing);
    hot = fill(pd, sw * 1.15) * writing * 0.3;
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  fx('zeroscan', 'Zero scan', 'SCANLINE', { size: 1.6, glow: 35, opacity: 100 }, `${ZERO_GLYPH}
    // A red scan line runs down the glyph every 4 s; the strokes it crosses light up and keep a
    // fading afterglow above it. The line is the cards' dotted guide.
    vec2 dz = sdZero(p, w, h);
    float dg = min(dz.x, dz.y), g = fill(dg, sw);
    float dy = p.y - mix(-1.35, 1.35, fract(T / 4.0)) * h;
    float after = dy < 0.0 ? exp(dy / (h * 0.45)) : 0.0;
    float hit = exp(-abs(dy) / (sw * 0.9));
    over(acc, cMuted, g * 0.3);
    over(acc, cBright, g * after * 0.85);
    over(acc, u_color, (1.0 - g) * hit * u_glow * 0.5 * exp(-max(dg - sw, 0.0) / (sw * 1.2)));
    over(acc, u_color, g * hit);
    hot = g * hit * 0.35;
    float guide = fill(length(vec2(mod(p.x + 4.0, 8.0) - 4.0, dy)), 0.75 * u_radius / 1.6);
    over(acc, u_color, guide * 0.5 * smoothstep(Wc * 0.5, Wc * 0.3, abs(p.x)));
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),

  fx('zeroroll', 'Odometer', 'ZERO COUNTER', { size: 1.6, glow: 30, opacity: 100 }, `
    // 5x7 dot-matrix drum: one turn through ten digits every 5 s, back onto zero with a last
    // give, then the slash lights red. Trail = three earlier drum positions.
    float Wc = u_res.x / u_dpr / u_scale, Hc = u_res.y / u_dpr / u_scale;
    float c = min(Hc * 0.8 / 9.0, Wc * 0.8 / 5.0), r = c * 0.36 * u_radius / 1.6;
    float T = t / 0.578;
    float ph = mod(T, 5.0);
    vec3 cMuted = vec3(0.502, 0.502, 0.522), cBright = vec3(0.94);
    vec4 acc = vec4(0.0);
    float hot = 0.0;
    vec2 cellG = vec2(p.x / c + 2.5, p.y / c + 0.5);
    float grid = fill(length((fract(cellG) - 0.5) * c), r) * step(0.0, cellG.x) * step(cellG.x, 5.0) * step(abs(p.y / c), 3.5);
    over(acc, cMuted, grid * 0.14);
    float lit = 0.0, slash = 0.0;
    for (int i = 0; i < 4; i++) {
      float v = ${ODO_V('(ph - float(i) * 0.015)')};
      vec2 g = vec2(p.x / c + 2.5, p.y / c + 4.5 + v * 9.0);
      float col = floor(g.x), row = floor(mod(g.y, 9.0)) - 1.0;
      float digit = mod(floor(g.y / 9.0), 10.0);
      float on = char5x7(27 + int(digit), vec2(col, row)) * fill(length((fract(g) - 0.5) * c), r);
      lit = max(lit, on * (i == 0 ? 1.0 : 0.5 / float(i)));
      if (i == 0 && digit < 0.5 && col + row == 5.0 && row >= 2.0 && row <= 4.0) slash = on;
    }
    float drum = smoothstep(4.6, 3.4, abs(p.y / c));
    float redA = smoothstep(2.4, 2.75, ph) * (1.0 - smoothstep(4.4, 4.9, ph));
    over(acc, u_color, (1.0 - lit) * redA * u_glow * 0.4 * exp(-max(seg(p, vec2(c, -c), vec2(-c, c)) - r, 0.0) / (c * 0.5)));
    over(acc, mix(cBright, u_color, slash * redA), lit * drum);
    hot = slash * redA * exp(-max(ph - 2.4, 0.0) * 3.0) * 0.4;
    ink_color = acc.rgb / max(acc.a, 1e-4);
    return vec2(acc.a, hot);`),
];

export const sections = [
  { id: 'logo', name: 'LOGO', effects: ['logoascii', 'logodither', 'logopixel', 'logohalftone', 'logoassemble', 'logotrace', 'logoglitch', 'logocrt', 'logoneon', 'logosplit', 'logoshine', 'logoemboss', 'logofill', 'logobleed', 'logodissolve', 'logopulse', 'logoshatter', 'logocontours', 'logotiles', 'logorain', 'logocoin'] },
  { id: 'wordmark', name: 'WORDMARK', effects: ['wordtype', 'worddrop', 'wordwave', 'wordpop', 'wordslide', 'wordglitch', 'wordscan', 'wordneon', 'wordshine', 'wordbars'] },
  { id: 'spinner', name: 'SPINNER', effects: ['spinarc', 'spindots', 'spinorbit', 'spinpulse', 'spinbars', 'spinsquares', 'spinaperture', 'spinhex', 'spinbrackets', 'spinstar', 'spininfinity', 'spinclock'] },
  { id: 'transfer', name: 'TRANSFER', effects: ['xferscene', 'xferstream', 'xferteleport', 'xferpile', 'xferpackets', 'xferbeam', 'xfersheets', 'xferwormhole', 'xfergrid', 'xferingest'] },
  { id: 'denoise', name: 'DENOISE', effects: ['dntiles', 'dniso', 'dnlens'] },
  { id: 'clock', name: 'CLOCK', effects: ['dialarrival', 'dialback', 'dialstation', 'dialorbit', 'dialminutes'] },
  { id: 'zero', name: 'ZERO', effects: ['zerosignal', 'zeroabsorb', 'zeroslash', 'zeroscan', 'zeroroll'] },
  { id: 'dots', name: 'DOTS', effects: ['ember', 'halftone', 'orbit', 'stage', 'ripple', 'vortex', 'tunnel', 'metaball', 'rackfocus', 'peaking', 'caustics', 'star', 'bokeh', 'murmuration', 'magnet'] },
  { id: 'dither', name: 'DITHER', effects: ['bayer', 'bayer8', 'bayersweep', 'ign', 'noisedither', 'fourtone', 'plasma', 'ditherblobs', 'cmyk', 'diamond', 'plusscreen', 'engrave', 'wavescreen', 'ringscreen', 'spiralscreen', 'hatch', 'stipple', 'ascii', 'moon'] },
  { id: 'pixel', name: 'PIXEL ART', effects: ['invaders', 'hearts', 'chomp', 'blocks', 'identicon', 'sierpinski', 'fire', 'pixelsea', 'pixelsky', 'snow', 'pixelrain', 'pixelwarp', 'skyline', 'flag', 'pong', 'loading8', 'mosaic', 'xtrans', 'subpixel', 'glitch', 'dissolve'] },
  { id: 'gradient', name: 'GRADIENT', effects: ['mesh', 'meshdrift', 'flowmesh', 'inkdrop', 'inkbloom', 'inkswirl', 'dye', 'silk', 'silkribbons', 'smokesilk', 'satin', 'velvet', 'marble', 'watercolor', 'petals', 'aurora', 'spotlight', 'grainy', 'conic', 'retrosun', 'lightleak', 'lavalamp', 'clouds', 'nebula', 'sunrise', 'holo', 'chrome', 'orbs', 'vapor', 'burst', 'dunes', 'ribbon', 'fog', 'haze', 'eclipse', 'prism', 'topoglow', 'breath', 'corners', 'riso', 'smoke', 'flare', 'goldenhour', 'pool', 'shine', 'glowripple', 'blinds'] },
  { id: 'lines', name: 'LINES', effects: ['scan', 'moire', 'contour', 'flow', 'zebra', 'terrain', 'hyperspace', 'rain', 'cross', 'globe', 'cube', 'harmonograph', 'strings', 'maze'] },
  { id: 'interface', name: 'INTERFACE', effects: ['bracket', 'histogram', 'parade', 'vectorscope', 'fingerprint', 'fader', 'sprocket', 'radar', 'spectrum', 'progress', 'iris', 'lissajous', 'voronoi', 'waveform', 'sequencer', 'spinners', 'ecg', 'horizon'] },
  { id: 'signal', name: 'SIGNAL', effects: ['hexdump', 'glyphrain', 'vhs', 'grain', 'morse', 'barcode'] },
  { id: 'trip', name: 'TRIP', effects: ['kaleido', 'mandelbrot', 'julia', 'spiral', 'warp', 'oilfilm', 'rainbowmoire', 'hypno', 'mandala', 'truchet', 'plasmarainbow', 'melt', 'breathing', 'flowerlife', 'checkertunnel', 'droste', 'chromatic', 'stainedglass', 'stargate', 'opart'] },
];

// Library order follows the sections; each effect carries its section id.
const byId = new Map(catalogue.map((effect) => [effect.id, effect]));
export const effects = sections.flatMap((section) => section.effects.map((id) => ({ ...byId.get(id), section: section.id })));
if (new Set(effects.map((effect) => effect.id)).size !== catalogue.length || effects.length !== catalogue.length || effects.some((effect) => !effect.glsl)) throw new Error('effects.js: every effect needs exactly one section');
