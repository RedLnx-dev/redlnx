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

// WebGL2 renderer of the Colorist wheel, in the vectorscope's place (scopes.js): Cb across, Cr
// up, centred, the outer ring and the reach of a Cb or Cr of 0.5 as the caller's frame says. The
// photo's colours are a float texture read one texel per sample (gl_VertexID), linear Rec.2020 at
// the Colorist's input.
//
// Two-pass rendering:
//   1. Accumulate samples into an offscreen RGBA16F density grid (Cb/Cr in [-0.5, 0.5]^2), storing
//      total density in R and in-focus band density in G with a soft gaussian splat.
//   2. Composite the AP1 hue slices (plus focused range edge rays) and screen-blend the
//      logarithmically compressed density cloud coloured by the vectorscope palette, so dense
//      neutrals stay smooth and saturated hues stay vivid instead of clipping to solid white.

import { compile } from './scope-gl.js';

const BIN_SIZE = 256;

const HUE = `
const vec3 LUMA = vec3(0.2126, 0.7152, 0.0722);
vec2 chromaOf(vec3 c) {
  float y = dot(c, LUMA);
  return vec2((c.b - y) / 1.8556, (c.r - y) / 1.5748);
}
// Hexagonal hue in degrees and chroma max - min, as range.rs reads them.
vec2 hueChroma(vec3 c) {
  float hi = max(c.r, max(c.g, c.b));
  float lo = min(c.r, min(c.g, c.b));
  float k = hi - lo;
  if (k <= 0.0) return vec2(0.0);
  float sector = hi == c.r ? mod((c.g - c.b) / k, 6.0) : hi == c.g ? (c.b - c.r) / k + 2.0 : (c.r - c.g) / k + 4.0;
  return vec2(sector * 60.0, k);
}
float hueDelta(float hue, float centre) {
  return abs(mod(hue - centre + 180.0, 360.0) - 180.0);
}
// The operator's falloff from a colour's centre to the edge of its range, chroma aside.
float reach(float hue, float centre, float range) {
  return max(0.0, 1.0 - hueDelta(hue, centre) / max(range, 1e-3));
}
vec3 vectorscopePalette(vec2 cbcr, vec3 neutral) {
  vec3 hue = vec3(0.5 + 1.5748 * cbcr.y, 0.0, 0.5 + 1.8556 * cbcr.x);
  hue.g = (0.5 - LUMA.r * hue.r - LUMA.b * hue.b) / LUMA.g;
  hue -= min(hue.r, min(hue.g, hue.b));
  hue /= max(max(hue.r, max(hue.g, hue.b)), 1e-6);
  return mix(neutral, hue, min(1.0, length(cbcr) * 3.4));
}
`;

const FULLSCREEN_VERTEX = `#version 300 es
void main() {
  vec2 corner = vec2(float((gl_VertexID & 1) << 2) - 1.0, float((gl_VertexID & 2) << 1) - 1.0);
  gl_Position = vec4(corner, 0.0, 1.0);
}
`;

const ACCUM_VERTEX = `#version 300 es
precision highp float;
precision highp int;
uniform highp sampler2D u_colours;
uniform int u_width;
uniform mat3 u_to_ap1;
uniform mat3 u_to_709;
uniform float u_gain;
uniform float u_point;
uniform float u_range[6];
uniform int u_focus;
out float v_focus;
${HUE}
vec3 encode(vec3 c) {
  vec3 a = abs(c);
  return sign(c) * mix(a * 12.92, 1.055 * pow(a, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, a));
}
void main() {
  vec3 c = texelFetch(u_colours, ivec2(gl_VertexID % u_width, gl_VertexID / u_width), 0).rgb;
  if (any(isnan(c)) || any(isinf(c))) {
    gl_Position = vec4(2.0, 2.0, 0.0, 1.0);
    v_focus = 0.0;
    return;
  }
  vec3 rec709 = u_to_709 * c * u_gain;
  vec2 direction = chromaOf(rec709);
  float len = length(direction);
  vec2 at = len > 0.0 ? direction / len * length(chromaOf(encode(rec709))) : vec2(0.0);
  // Map Cb/Cr in [-0.5, 0.5] to clip space [-1, 1].
  gl_Position = vec4(at * 2.0, 0.0, 1.0);
  gl_PointSize = u_point;
  if (u_focus >= 0) {
    float inside = reach(hueChroma(u_to_ap1 * c).x, 60.0 * float(u_focus), u_range[u_focus]);
    v_focus = inside * smoothstep(0.0, 0.035, length(at));
  } else {
    v_focus = 1.0;
  }
}
`;

const ACCUM_FRAGMENT = `#version 300 es
precision highp float;
in float v_focus;
out vec4 outColor;
void main() {
  vec2 d = gl_PointCoord - 0.5;
  float r2 = dot(d, d);
  if (r2 > 0.25) discard;
  float w = exp(-r2 * 13.0);
  outColor = vec4(w, w * v_focus, 0.0, 0.0);
}
`;

const COMPOSITE_FRAGMENT = `#version 300 es
precision highp float;
precision highp int;
uniform vec2 u_centre;
uniform float u_radius;
uniform float u_extent;
uniform mat3 u_to_ap1;
uniform mat3 u_to_709;
uniform float u_range[6];
uniform vec3 u_swatch[6];
uniform int u_focus;
uniform vec3 u_neutral;
uniform highp sampler2D u_density;
uniform float u_ref_peak;
uniform float u_texel;
uniform int u_has_density;
out vec4 outColor;
${HUE}

vec2 sampleDensity(vec2 uv) {
  vec2 o = vec2(u_texel, 0.0);
  vec2 c = texture(u_density, uv).rg;
  vec2 n = texture(u_density, uv + o.yx).rg;
  vec2 s = texture(u_density, uv - o.yx).rg;
  vec2 e = texture(u_density, uv + o.xy).rg;
  vec2 w = texture(u_density, uv - o.xy).rg;
  return c * 0.44 + (n + s + e + w) * 0.14;
}

void main() {
  vec2 p = (gl_FragCoord.xy - u_centre) / u_radius;
  float r = length(p);
  // The linear colour of no luma with this Cb/Cr: its AP1 hue is every colour's on the ray.
  vec3 rec709 = vec3(1.5748 * p.y, 0.0, 1.8556 * p.x);
  rec709.g = -(LUMA.r * rec709.r + LUMA.b * rec709.b) / LUMA.g;
  float hue = hueChroma(u_to_ap1 * inverse(u_to_709) * rec709).x;

  // AP1 hue slices under the cloud, lifting the focused band and framing its range edges.
  float envelope = smoothstep(0.0, 0.85, r) * (1.0 - smoothstep(0.96, 1.04, r));
  vec3 slice_rgb = vec3(0.0);
  float slice_a = 0.0;
  for (int k = 0; k < 6; k++) {
    float strength = u_focus < 0 ? 0.12 : k == u_focus ? 0.34 : 0.025;
    float a = reach(hue, 60.0 * float(k), u_range[k]) * strength * envelope;
    slice_rgb += u_swatch[k] * a;
    slice_a += a;
  }
  if (u_focus >= 0 && u_range[u_focus] < 179.0) {
    float edge_deg = abs(hueDelta(hue, 60.0 * float(u_focus)) - u_range[u_focus]);
    float edge_px = edge_deg * 0.01745329 * r * u_radius;
    float ray = (1.0 - smoothstep(0.55, 1.75, edge_px))
      * smoothstep(0.08, 0.16, r)
      * (1.0 - smoothstep(0.95, 1.01, r));
    float ray_a = ray * 0.65;
    slice_rgb += u_swatch[u_focus] * ray_a;
    slice_a += ray_a;
  }
  slice_a = min(slice_a, 1.0);
  slice_rgb = min(slice_rgb, vec3(slice_a));

  vec3 cloud_premul = vec3(0.0);
  float cloud_a = 0.0;
  if (u_has_density == 1 && r < 1.05) {
    vec2 cbcr = p / (2.0 * u_extent);
    vec2 uv = cbcr + 0.5;
    if (all(greaterThanEqual(uv, vec2(0.0))) && all(lessThanEqual(uv, vec2(1.0)))) {
      vec2 dens = sampleDensity(uv);
      float total_a = clamp(log(1.0 + dens.x * 3.2) / log(1.0 + u_ref_peak * 3.2), 0.0, 1.0);
      float focus_a = clamp(log(1.0 + dens.y * 3.8) / log(1.0 + u_ref_peak * 2.2), 0.0, 1.0);
      // Soft edge roll-off near the outer ring so the cloud stays inside the graticule.
      float ring_mask = 1.0 - smoothstep(0.96, 1.05, r);
      cloud_a = (u_focus < 0 ? total_a : clamp(total_a * 0.22 + focus_a * 0.96, 0.0, 1.0)) * ring_mask;
      vec3 pal = vectorscopePalette(cbcr, u_neutral);
      if (u_focus >= 0) {
        float share = clamp(focus_a / max(total_a, 1e-4), 0.0, 1.0);
        pal = mix(pal * 0.72, min(pal * 1.12, vec3(1.0)), share);
      }
      cloud_premul = pal * cloud_a;
    }
  }

  // Premultiplied Porter-Duff screen blend: preserves hue saturation over the AP1 slice gradient.
  vec3 rgb = slice_rgb + cloud_premul - slice_rgb * cloud_premul;
  float a = slice_a + cloud_a - slice_a * cloud_a;
  outColor = vec4(rgb, clamp(a, 0.0, 1.0));
}
`;

// Fallback dot shader when float/half-float FBO rendering is unavailable.
const FALLBACK_DOT_VERTEX = `#version 300 es
precision highp float;
precision highp int;
uniform highp sampler2D u_colours;
uniform int u_width;
uniform mat3 u_to_ap1;
uniform mat3 u_to_709;
uniform float u_gain;
uniform vec2 u_scale;
uniform float u_point;
uniform float u_range[6];
uniform int u_focus;
uniform vec3 u_neutral;
out vec3 v_colour;
out float v_alpha;
${HUE}
vec3 encode(vec3 c) {
  vec3 a = abs(c);
  return sign(c) * mix(a * 12.92, 1.055 * pow(a, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, a));
}
void main() {
  vec3 c = texelFetch(u_colours, ivec2(gl_VertexID % u_width, gl_VertexID / u_width), 0).rgb;
  if (any(isnan(c)) || any(isinf(c))) {
    gl_Position = vec4(2.0, 2.0, 0.0, 1.0);
    return;
  }
  vec3 rec709 = u_to_709 * c * u_gain;
  vec2 direction = chromaOf(rec709);
  float len = length(direction);
  vec2 at = len > 0.0 ? direction / len * length(chromaOf(encode(rec709))) : vec2(0.0);
  gl_Position = vec4(at * u_scale, 0.0, 1.0);
  gl_PointSize = u_point;
  v_colour = vectorscopePalette(at, u_neutral);
  v_alpha = 1.0;
  if (u_focus >= 0) {
    float inside = reach(hueChroma(u_to_ap1 * c).x, 60.0 * float(u_focus), u_range[u_focus]);
    v_alpha = mix(0.15, 1.4, inside * smoothstep(0.0, 0.04, length(at)));
  }
}
`;

const FALLBACK_DOT_FRAGMENT = `#version 300 es
precision highp float;
in vec3 v_colour;
in float v_alpha;
uniform float u_alpha;
out vec4 outColor;
void main() {
  float a = u_alpha * v_alpha * smoothstep(0.5, 0.2, length(gl_PointCoord - 0.5));
  outColor = vec4(v_colour * a, a);
}
`;

/// One WebGL2 context drawing the Colorist wheel into `canvas`; null without WebGL2.
export function createWheelRenderer(canvas) {
  const gl = canvas.getContext('webgl2', {
    alpha: true,
    premultipliedAlpha: true,
    antialias: true,
    depth: false,
    stencil: false,
  });
  if (!gl) return null;

  let accum = null;
  let composite = null;
  let fallbackDots = null;
  try {
    accum = compile(gl, ACCUM_VERTEX, ACCUM_FRAGMENT);
    composite = compile(gl, FULLSCREEN_VERTEX, COMPOSITE_FRAGMENT);
    fallbackDots = compile(gl, FALLBACK_DOT_VERTEX, FALLBACK_DOT_FRAGMENT);
  } catch (error) {
    console.error(`[motion] colorist wheel: ${error.message}`);
    return null;
  }

  const at = (program, names) =>
    Object.fromEntries(names.map((name) => [name, gl.getUniformLocation(program, name)]));
  const au = at(accum, [
    'u_colours', 'u_width', 'u_to_ap1', 'u_to_709', 'u_gain', 'u_point', 'u_range', 'u_focus',
  ]);
  const cu = at(composite, [
    'u_centre', 'u_radius', 'u_extent', 'u_to_ap1', 'u_to_709', 'u_range', 'u_swatch',
    'u_focus', 'u_neutral', 'u_density', 'u_ref_peak', 'u_texel', 'u_has_density',
  ]);
  const fu = at(fallbackDots, [
    'u_colours', 'u_width', 'u_to_ap1', 'u_to_709', 'u_gain', 'u_scale', 'u_point',
    'u_range', 'u_focus', 'u_neutral', 'u_alpha',
  ]);

  const empty = gl.createVertexArray();
  const texture = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, texture);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);

  // Offscreen RGBA16F accumulation target (WebGL2 core guarantees LINEAR filtering on RGBA16F).
  let fbo = null;
  let densityTex = null;
  let useDensityFbo = false;
  if (gl.getExtension('EXT_color_buffer_float') || gl.getExtension('EXT_color_buffer_half_float')) {
    densityTex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, densityTex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, BIN_SIZE, BIN_SIZE, 0, gl.RGBA, gl.HALF_FLOAT, null);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    fbo = gl.createFramebuffer();
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, densityTex, 0);
    useDensityFbo = gl.checkFramebufferStatus(gl.FRAMEBUFFER) === gl.FRAMEBUFFER_COMPLETE;
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    if (!useDensityFbo) {
      gl.deleteFramebuffer(fbo);
      gl.deleteTexture(densityTex);
      fbo = null;
      densityTex = null;
    }
  }

  let colours = null;

  /// Uploads `{ width, height, toAp1, to709, pixels }` (coloristWheelColours); null clears it.
  function setColours(next) {
    if (gl.isContextLost()) return;
    colours = next?.width && next.height ? next : null;
    if (!colours) return;
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB32F, colours.width, colours.height, 0, gl.RGB, gl.FLOAT, colours.pixels);
  }

  /// `radius` is the outer ring's in device pixels and `extent` the rings a Cb or Cr of 0.5
  /// reaches; `focus` is a colour (0..5, R Y G C B M) or -1, `ranges` the six Range values,
  /// `gain` the Exposure gain, `swatches` six [r, g, b] and `neutral` the grey of the cloud, 0..1.
  function draw({ width, height, dpr, radius, extent, focus, ranges, gain, swatches, neutral }) {
    if (gl.isContextLost()) return;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    gl.bindVertexArray(empty);
    gl.enable(gl.BLEND);

    if (!colours) {
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.viewport(0, 0, width, height);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      return;
    }

    const samples = colours.width * colours.height;

    if (useDensityFbo) {
      // Pass 1: accumulate soft gaussian splats into the 256x256 density field.
      gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
      gl.viewport(0, 0, BIN_SIZE, BIN_SIZE);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.blendFunc(gl.ONE, gl.ONE);
      gl.useProgram(accum);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.uniform1i(au.u_colours, 0);
      gl.uniform1i(au.u_width, colours.width);
      gl.uniformMatrix3fv(au.u_to_ap1, true, colours.toAp1);
      gl.uniformMatrix3fv(au.u_to_709, true, colours.to709);
      gl.uniform1f(au.u_gain, gain);
      gl.uniform1f(au.u_point, 2.8);
      gl.uniform1fv(au.u_range, ranges);
      gl.uniform1i(au.u_focus, focus);
      gl.drawArrays(gl.POINTS, 0, samples);
    }

    // Pass 2: composite AP1 slices + range boundaries + log-density vectorscope cloud.
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, width, height);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.useProgram(composite);
    gl.uniform2f(cu.u_centre, width / 2, height / 2);
    gl.uniform1f(cu.u_radius, radius);
    gl.uniform1f(cu.u_extent, extent);
    gl.uniformMatrix3fv(cu.u_to_ap1, true, colours.toAp1);
    gl.uniformMatrix3fv(cu.u_to_709, true, colours.to709);
    gl.uniform1fv(cu.u_range, ranges);
    gl.uniform3fv(cu.u_swatch, swatches.flat());
    gl.uniform1i(cu.u_focus, focus);
    gl.uniform3fv(cu.u_neutral, neutral);
    gl.uniform1f(cu.u_ref_peak, Math.max(8, samples / 260));
    gl.uniform1f(cu.u_texel, 0.75 / BIN_SIZE);
    gl.uniform1i(cu.u_has_density, useDensityFbo ? 1 : 0);
    if (useDensityFbo) {
      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_2D, densityTex);
      gl.uniform1i(cu.u_density, 1);
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    if (!useDensityFbo) {
      gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.useProgram(fallbackDots);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.uniform1i(fu.u_colours, 0);
      gl.uniform1i(fu.u_width, colours.width);
      gl.uniformMatrix3fv(fu.u_to_ap1, true, colours.toAp1);
      gl.uniformMatrix3fv(fu.u_to_709, true, colours.to709);
      gl.uniform1f(fu.u_gain, gain);
      const reach = radius * extent * 2;
      gl.uniform2f(fu.u_scale, reach / (width / 2), reach / (height / 2));
      gl.uniform1f(fu.u_point, 2.0 * dpr);
      gl.uniform1fv(fu.u_range, ranges);
      gl.uniform1i(fu.u_focus, focus);
      gl.uniform3fv(fu.u_neutral, neutral);
      gl.uniform1f(fu.u_alpha, 0.25);
      gl.drawArrays(gl.POINTS, 0, samples);
    }
  }

  function dispose() {
    gl.deleteProgram(accum);
    gl.deleteProgram(composite);
    gl.deleteProgram(fallbackDots);
    gl.deleteVertexArray(empty);
    gl.deleteTexture(texture);
    if (fbo) gl.deleteFramebuffer(fbo);
    if (densityTex) gl.deleteTexture(densityTex);
    gl.getExtension('WEBGL_lose_context')?.loseContext();
  }

  return { canvas, gl, draw, setColours, dispose };
}
