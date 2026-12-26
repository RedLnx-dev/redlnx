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

// The scene of the feedback dialog, on its own so it is fetched and compiled
// only when that opens: an overflowing DM box spits letters at an invisible
// wall while the ISSUES cabinet beside it opens and files one. Boxes traced
// exactly, a few rays per art pixel, in black, white and the accent.

import { TEXT_CHARS } from './glsl.js';

// Seconds of effect time one round takes, and where the loop starts: at the
// first bump, so a still frame shows the joke too.
const ROUND = 7.2;
const START = 0.95;

/// Effect time after which the scene repeats.
export const WRONG_CHANNEL_LOOP = ROUND;
/// Drawings a second.
export const WRONG_CHANNEL_FPS = 12;

const WORDS = ['WRONG CHANNEL', 'ISSUES', 'DM', '#42 OPEN'];
// The shared font has no '#': it comes out as -1, and typed() draws it.
const letters = [...WORDS.join('')].map((c) => TEXT_CHARS.indexOf(c));
// Where a word starts in TEXT, and its length.
const word = (w) => `ivec2(${WORDS.slice(0, WORDS.indexOf(w)).join('').length}, ${w.length})`;

// What the boxes are fixed to: part() knows them by number. The mailbox carries its
// door, the letters in its mouth and those on the ground (PILE_AT, PILE_TURN).
const [WORLD, MAILBOX, PILE, CABINET, DRAWER, FOLDER, FLYING] = [0, 1, 2, 11, 12, 13, 14];
// Past the albedos, tones that are not shaded.
const [BLACK, WHITE, RED, LETTER] = [2, 3, 4, 5];
// Part, tone, centre, half size.
const BOXES = [
  [WORLD, 0.266, -3.75, -1.55, 0, 1.5, 0.15, 1.35],
  [WORLD, 0.069, -3.75, -2.05, 0, 1.05, 0.35, 0.9],
  [WORLD, 0.069, -3.75, -2.75, 0, 0.55, 0.35, 0.5],
  [WORLD, 0.266, 3.75, -1.55, 0, 1.75, 0.15, 1.35],
  [WORLD, 0.069, 3.75, -2.05, 0, 1.25, 0.35, 0.9],
  [WORLD, 0.069, 3.75, -2.75, 0, 0.65, 0.35, 0.5],
  [WORLD, 0.153, -3.9, -0.75, 0, 0.13, 0.65, 0.13],
  [MAILBOX, 0.462, 0, 0.36, 0, 1, 0.36, 0.62],
  [MAILBOX, BLACK, 1, 0.55, 0, 0.012, 0.45, 0.5],
  [MAILBOX, BLACK, -0.12, 0.58, 0.63, 0.62, 0.36, 0.02],
  [PILE, 0.631, 0, 0, 0, 0.45, 0.04, 0.6],
  [CABINET, 0.027, 0, 1.5, 0, 1.08, 1.5, 0.75],
  ...[1.5, 0.55].flatMap((y) => [
    [CABINET, WHITE, 0, y, 0.76, 0.98, 0.41, 0.06],
    [CABINET, BLACK, 0, y - 0.24, 0.84, 0.28, 0.05, 0.03],
    [CABINET, BLACK, 0, y + 0.14, 0.83, 0.38, 0.035, 0.02],
  ]),
  [DRAWER, WHITE, 0, 0, 0, 0.98, 0.41, 0.06],
  [DRAWER, BLACK, 0, -0.24, 0.08, 0.28, 0.05, 0.03],
  [DRAWER, 0.045, 0, -0.08, -0.62, 0.84, 0.31, 0.6],
  ...[0, 1, 2, 3, 4].map((i) => [DRAWER, i % 2 ? 0.807 : 0.434, 0, 0.14 + 0.05 * (i % 2), -0.2 - 0.2 * i, 0.76, 0.25, 0.025]),
  [FOLDER, RED, 0, 0, 0, 0.76, 0.4, 0.035],
  [FOLDER, RED, -0.44, 0.48, 0, 0.27, 0.1, 0.035],
  ...[3, 4, 5, 6, 7, 8, 9, 10, 14, 15, 16].map((part) => [part, LETTER, 0, 0, 0, 0.46, 0.29, 0.035]),
];
const f = (n) => n.toFixed(3);
const vectors = (list) => `vec3[${list.length}](${list.map((v) => `vec3(${v.map(f).join(', ')})`).join(', ')})`;

export const wrongChannel = {
  id: 'wrongchannel',
  name: 'Wrong channel',
  family: '3D',
  defaults: {},
  head: `
const int TEXT[${letters.length}] = int[${letters.length}](${letters.join(', ')});
const int BOXES = ${BOXES.length};
const vec2 KIND[BOXES] = vec2[BOXES](${BOXES.map(([part, tone]) => `vec2(${f(part)}, ${f(tone)})`).join(', ')});
const vec3 CENTRE[BOXES] = ${vectors(BOXES.map((b) => b.slice(2, 5)))};
const vec3 HALF[BOXES] = ${vectors(BOXES.map((b) => b.slice(5)))};
const float FAR = 60.0, TAN = 0.2217, FLIGHT = 0.42;
const float SHOT[3] = float[3](0.35, 1.25, 2.15);
const vec3 EYE = vec3(-0.4, 3.4, 12.4), SUN = vec3(-0.358, 0.717, 0.597);
const vec3 MAIL = vec3(-3.9, -0.1, 0.0), FILES = vec3(3.8, -1.4, -0.1), WALL = vec3(0.15, 0.75, 0.0);
// The door, the letters in the mouth, those on the ground: place and turn, from the mailbox.
const vec3 PILE_AT[9] = ${vectors([[1.42, -0.12, 0], [1.12, 0.35, 0.15], [1.08, 0.62, -0.1], [1.15, 0.86, 0.12], [0.98, 1.05, -0.15], [1.3, 0.14, -0.2], [1.25, -1.25, 0.75], [0.75, -1.25, 1], [-0.85, -1.25, 0.95]])};
const vec3 PILE_TURN[9] = ${vectors([[0, 0, -0.3], [0.2, 0.5, 0.3], [-0.3, 0.5, -0.35], [0.1, 0.5, 0.55], [0.4, 0.5, 0.1], [1.2, 0.5, -0.1], [-1.571, 0, 0.4], [-1.571, 0, -0.5], [-1.571, 0, 1.1]])};

float g_t, g_unit;
vec3 g_x, g_y, g_z, g_ray;
// The mailbox recoils at every shot: its turn, the turn of what stays on the ground, its size.
mat3 g_box, g_still, g_files;
vec3 g_squash, g_drawer;
// Where the current part stands: origin, turn, size (0 hides it).
vec3 g_at, g_size;
mat3 g_turn;
// Nearest hit of the ray: view depth, normal, tone.
float g_d, g_tone;
vec3 g_n;

float span(float a, float b) { return clamp((g_t - a) / (b - a), 0.0, 1.0); }

mat3 turn(vec3 a) {
  vec3 s = sin(a), c = cos(a);
  return mat3(1.0, 0.0, 0.0, 0.0, c.x, s.x, 0.0, -s.x, c.x) * mat3(c.y, 0.0, -s.y, 0.0, 1.0, 0.0, s.y, 0.0, c.y)
    * mat3(c.z, s.z, 0.0, -s.z, c.z, 0.0, 0.0, 0.0, 1.0);
}

// Where letter i meets the wall.
vec3 bump(int i) { return vec3(-0.25, 0.95 - 0.12 * float(i), 0.1); }

void part(int i) {
  g_at = vec3(0.0);
  g_turn = mat3(1.0);
  g_size = vec3(1.0);
  vec3 way = vec3(0.0);
  if (i >= ${FLYING}) {
    float a = g_t - SHOT[i - ${FLYING}], k = a / FLIGHT, fall = a - FLIGHT;
    vec3 to = bump(i - ${FLYING});
    g_size = vec3(a < 0.0 || a > 1.9 ? 0.0 : 1.15);
    if (fall < 0.0) {
      g_at = mix(vec3(-2.7, 0.5, 0.3), to, k) + vec3(0.0, 2.6 * k * (1.0 - k), 0.0);
      way = vec3(0.2, 0.4, 0.5 - 7.0 * k);
    } else {
      // Flat against the wall for a moment, then down into the void.
      g_at = to + vec3(-0.9 * fall, 0.9 * fall - 5.2 * fall * fall, 0.5 * fall);
      way = vec3(0.2, 0.4, 0.4) + fall * vec3(2.0, 3.0, 5.0);
      if (fall < 0.14) g_size = vec3(0.45, 1.6, 1.15);
    }
  } else if (i >= ${CABINET}) {
    g_turn = g_files;
    // Closing, the cabinet settles under the knock.
    if (i == ${CABINET}) g_size.y = g_t > 6.72 && g_t < 6.88 ? 0.96 : 1.0;
    else g_at = g_drawer;
    if (i == ${FOLDER}) {
      float drop = span(4.2, 4.85);
      g_at += vec3(0.0, mix(2.4, 0.3, drop * drop), -0.5);
      if (g_t < 4.15 || g_t > 6.9) g_size = vec3(0.0);
    }
    g_at = FILES + g_files * g_at;
  } else if (i >= ${PILE}) {
    way = PILE_TURN[i - ${PILE}];
    g_at = PILE_AT[i - ${PILE}];
    g_turn = g_at.y < -1.0 ? g_still : g_box;
    g_at = MAIL + g_turn * (g_at.y < -1.0 ? g_at : g_at * g_squash);
  } else if (i == ${MAILBOX}) {
    g_at = MAIL;
    g_turn = g_box;
    g_size = g_squash;
  }
  g_turn *= turn(way);
}

// The rounded top of the mailbox: a cylinder lying along x.
void lid() {
  vec3 o = (EYE - MAIL) * g_box / g_squash - vec3(0.0, 0.72, 0.0), r = g_ray * g_box / g_squash;
  float a = dot(r.yz, r.yz), b = dot(o.yz, r.yz), h = b * b - a * (dot(o.yz, o.yz) - 0.3844);
  float side = (-b - sqrt(max(h, 0.0))) / a, end = -(sign(r.x) + o.x) / r.x, near = max(side, end);
  if (h < 0.0 || near > min((-b + sqrt(max(h, 0.0))) / a, (sign(r.x) - o.x) / r.x)) return;
  g_d = near;
  g_n = normalize(g_box * ((side > end ? vec3(0.0, (o + r * near).yz) : vec3(-sign(r.x), 0.0, 0.0)) / g_squash));
  g_tone = 0.462;
}

void scan(vec2 g) {
  vec2 v = (g + 0.5 - 0.5 * u_res) / g_unit * TAN;
  g_ray = g_z + g_x * v.x - g_y * v.y;
  g_d = FAR;
  g_n = vec3(0.0);
  g_tone = ${f(BLACK)};
  lid();
  for (int i = 0; i < BOXES; i++) {
    part(int(KIND[i].x));
    if (g_size.x == 0.0) continue;
    vec3 o = (EYE - g_at) * g_turn / g_size, r = g_ray * g_turn / g_size + 1e-7;
    vec3 a = (CENTRE[i] - o) / r, k = HALF[i] / abs(r), lo = a - k, hi = a + k;
    float near = max(max(lo.x, lo.y), lo.z);
    if (near > min(min(hi.x, hi.y), hi.z) || near < 0.0 || near > g_d) continue;
    g_d = near;
    g_n = normalize(g_turn * (-sign(r) * step(vec3(near), lo) / g_size));
    g_tone = KIND[i].y;
    if (g_tone == ${f(LETTER)}) {
      // The flap, on both faces.
      vec3 q = o + r * near;
      g_tone = abs(q.z) > 0.03 && abs(q.y / 0.29 - 1.1 * abs(q.x) / 0.46 + 0.15) < 0.13 ? ${f(BLACK)} : ${f(WHITE)};
    }
  }
}

vec2 pixelOf(vec3 q) {
  q -= EYE;
  return floor(0.5 * u_res + vec2(dot(q, g_x), -dot(q, g_y)) / dot(q, g_z) / TAN * g_unit + 0.5);
}
// Whether letter v has a dot at c.
bool typed(int v, vec2 c) {
  if (v >= 0) return char5x7(v, c) > 0.5;
  return min(c.x, c.y) >= 0.0 && c.x < 5.0 && c.y < 7.0 && (c.x == 1.0 || c.x == 3.0 || c.y == 2.0 || c.y == 4.0);
}
bool within(vec2 g, vec2 at, vec2 size) { return all(greaterThanEqual(g, at)) && all(lessThan(g, at + size)); }`,
  glsl: `
    vec2 g = floor(vec2(gl_FragCoord.x, u_res.y - gl_FragCoord.y));
    g_t = mod(t + ${START.toFixed(2)}, ${ROUND.toFixed(1)});
    g_unit = 0.5 * min(u_res.y, u_res.x / 2.25);
    g_z = normalize(vec3(0.0, 0.25, 0.0) - EYE);
    g_x = normalize(cross(g_z, vec3(0.0, 1.0, 0.0)));
    g_y = cross(g_x, g_z);
    // Time since the last bump, and where it was.
    float kick = 0.0, since = 1e3;
    vec3 hit = vec3(0.0);
    for (int i = 0; i < 3; i++) {
      float a = g_t - SHOT[i];
      if (a >= 0.0 && a < 0.26) kick = 1.0;
      if (a >= FLIGHT) { since = a - FLIGHT; hit = bump(i); }
    }
    g_still = turn(vec3(0.0, 0.3, 0.0));
    g_box = g_still * turn(vec3(0.0, 0.0, 0.1 * kick));
    g_squash = vec3(1.0 - 0.1 * kick, 1.0 + 0.12 * kick, 1.0);
    g_files = turn(vec3(0.0, -0.34, 0.0));
    g_drawer = vec3(0.0, 2.45, 0.76 + 1.05 * (1.0 - pow(1.0 - span(3.5, 4.1), 3.0)) * (1.0 - pow(span(6.35, 6.75), 2.0)));

    // The pixel, then its right and lower neighbours: outlines sit where they differ, and the
    // lines of the wall's grid where it changes cell. The bound is a uniform that is never above
    // zero, so compilers keep the loop instead of writing the scene out three times.
    mat3 wall = turn(vec3(0.0, -1.0, 0.0));
    bool edge = false, line = false;
    float d = 0.0, tone_ = 0.0;
    vec3 n = vec3(0.0);
    vec2 cell = vec2(0.0);
    for (int i = 0; i < 3 + min(u_count, 0); i++) {
      scan(g + vec2(i == 1, i == 2));
      float far = dot(WALL - EYE, wall[2]) / dot(g_ray, wall[2]);
      vec3 q = EYE + g_ray * far - WALL;
      vec2 on = vec2(dot(q, wall[0]), q.y), id = floor(on / 0.42);
      if (i == 0) {
        d = g_d;
        n = g_n;
        tone_ = g_tone;
        cell = id;
        // The wall only shows around the last bump.
        float ring = length(on - vec2(0.0, hit.y - WALL.y)), reach = 0.5 + since * 3.4;
        line = since < 0.7 && far < d && ring < reach && ring > reach - 1.5 && max(abs(on.x), abs(on.y)) < 2.1;
      } else {
        edge = edge || abs(g_d - d) > 0.22 || distance(g_n, n) > 0.5;
        if (id != cell) cell = vec2(1e3);
      }
    }
    line = line && cell.x == 1e3;

    // Five flat tones: black, white and three clean patterns.
    float level = min(tone_ - 2.0, 1.0);
    if (tone_ < ${f(BLACK)}) level = floor(smoothstep(0.1, 0.8, sqrt(tone_ * (0.86 * max(dot(n, SUN), 0.0) + 0.06))) * 4.0 + 0.5) / 4.0;
    bool ink = edge ? level < 0.5 : bayer(g) < level, red = tone_ == ${f(RED)};
    if (line) { ink = true; red = false; }

    // A few stars, in the void only.
    vec2 patch_ = floor(g / 26.0);
    if (d == FAR && hash(patch_) < 0.45 && g - patch_ * 26.0 == floor(hash2(patch_ + 3.0) * 26.0)) ink = true;

    if (since < 0.2) {
      vec2 q = g - pixelOf(vec3(WALL.x, hit.yz));
      float a = floor(atan(q.y, q.x) / 0.7854 + 0.5) * 0.7854;
      if (q.x < 2.0 && abs(q.y * cos(a) - q.x * sin(a)) < 0.5 && length(q) > 6.0 && length(q) < 13.0) { ink = true; red = false; }
    }

    // Labels are typed on whole pixels, over the solids: a word, where it starts, pixels to a dot.
    ivec2 word_ = ${word('DM')};
    vec2 at = pixelOf(MAIL + g_box * (vec3(-0.12, 0.58, 0.65) * g_squash)) - vec2(11.0, 7.0);
    float dot_ = 2.0;
    bool type = true;
    if (g.x > 0.5 * u_res.x) {
      word_ = ${word('ISSUES')};
      at = pixelOf(FILES + g_files * (g_drawer + vec3(0.0, 0.11, 0.09))) - vec2(17.0, 3.0);
      dot_ = 1.0;
      type = false;
    }
    vec2 flag = pixelOf(vec3(3.7, 2.5, 0.4)) - vec2(28.0, 8.0);
    if (g_t > 5.05 && g_t < 6.7 && within(g, flag, vec2(56.0, 13.0))) {
      word_ = ${word('#42 OPEN')};
      at = flag + vec2(5.0, 3.0);
      ink = red = type = true;
    }
    if (since < 0.85) {
      // It shakes as it appears.
      float shake = since < 0.25 ? (mod(floor(since * 12.0), 2.0) < 0.5 ? -2.0 : 2.0) : 0.0;
      vec2 size = vec2(89.0, 15.0), box_ = vec2(pixelOf(WALL).x - 44.0 + shake, 6.0);
      if (within(g, box_ + 2.0, size)) ink = red = true;
      if (within(g, box_, size)) {
        word_ = ${word('WRONG CHANNEL')};
        at = box_ + vec2(6.0, 4.0);
        dot_ = 1.0;
        ink = !within(g, box_ + 1.0, size - 2.0) || within(g, box_ + 2.0, size - 4.0);
        red = type = false;
      }
    }
    vec2 c = floor((g - at) / dot_);
    int letter = int(floor(c.x / 6.0));
    if (letter >= 0 && letter < word_.y && typed(TEXT[word_.x + letter], vec2(c.x - 6.0 * float(letter), c.y))) { ink = type; red = false; }
    ink_color = !ink ? vec3(0.031, 0.031, 0.039) : red ? u_color : vec3(0.918, 0.902, 0.88);
    return vec2(1.0, 0.0);`,
};
