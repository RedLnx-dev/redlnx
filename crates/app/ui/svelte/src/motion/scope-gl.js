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

// WebGL2 renderer of the Mood panel's 3D scopes. The photo is a texture; the vertex shader reads
// one texel per vertex (gl_VertexID), so no vertex data is uploaded. Modes: 'cloud' draws every
// pixel as a dot of its own colour at its Oklab position (a, b across, L up: a vectorscope lifted
// by tone); 'relief' draws the photo's luma as a height field of lines along its rows and columns.
// Guides (the base circle and the axis of the cloud, the frame of the relief) are line lists.

const DATA_VERTEX = `#version 300 es
precision highp float;
precision highp int;
uniform sampler2D u_image;
uniform sampler2D u_previous;
uniform float u_mix;
uniform ivec2 u_size;
uniform int u_mode;
uniform int u_stride;
uniform mat4 u_view;
uniform float u_point;
out vec3 v_color;
vec3 oklab(vec3 srgb) {
  vec3 c = mix(srgb / 12.92, pow((srgb + 0.055) / 1.055, vec3(2.4)), step(0.04045, srgb));
  float l = pow(0.4122214708 * c.r + 0.5363325363 * c.g + 0.0514459929 * c.b, 1.0 / 3.0);
  float m = pow(0.2119034982 * c.r + 0.6806995451 * c.g + 0.1073969566 * c.b, 1.0 / 3.0);
  float s = pow(0.0883024619 * c.r + 0.2817188376 * c.g + 0.6299787005 * c.b, 1.0 / 3.0);
  return vec3(0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
              1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
              0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s);
}
void main() {
  ivec2 t;
  if (u_mode == 0) {
    t = ivec2(gl_VertexID % u_size.x, gl_VertexID / u_size.x);
  } else {
    // Relief: line segments of the grid every u_stride texels, rows (mode 1) or columns (mode 2).
    int gw = (u_size.x - 1) / u_stride + 1, gh = (u_size.y - 1) / u_stride + 1;
    int seg = gl_VertexID / 2, end = gl_VertexID % 2;
    t = u_mode == 1 ? ivec2(seg % (gw - 1) + end, seg / (gw - 1)) : ivec2(seg / (gh - 1), seg % (gh - 1) + end);
    t *= u_stride;
  }
  t = min(t, u_size - 1);
  vec3 c = texelFetch(u_image, t, 0).rgb;
  // Between two frames of a drag each dot glides from its previous colour.
  if (u_mix < 1.0) c = mix(texelFetch(u_previous, t, 0).rgb, c, u_mix);
  vec3 pos;
  if (u_mode == 0) {
    vec3 lab = oklab(c);
    pos = vec3(lab.y * 8.0, lab.x * 2.0 - 1.0, -lab.z * 8.0);
  } else {
    vec2 uv = (vec2(t) + 0.5) / vec2(u_size);
    float aspect = float(u_size.x) / float(u_size.y);
    vec2 span = aspect > 1.0 ? vec2(1.0, 1.0 / aspect) : vec2(aspect, 1.0);
    pos = vec3((uv.x - 0.5) * 2.0 * span.x, dot(c, vec3(0.2126, 0.7152, 0.0722)) * 0.6 - 0.3, (uv.y - 0.5) * 2.0 * span.y);
  }
  gl_Position = u_view * vec4(pos, 1.0);
  gl_PointSize = u_point;
  v_color = c;
}
`;

const DATA_FRAGMENT = `#version 300 es
precision highp float;
in vec3 v_color;
uniform float u_alpha;
uniform int u_round;
out vec4 outColor;
void main() {
  float a = u_alpha;
  if (u_round == 1) a *= smoothstep(0.5, 0.3, length(gl_PointCoord - 0.5));
  outColor = vec4(v_color * a, a);
}
`;

const GUIDE_VERTEX = `#version 300 es
in vec3 a_pos;
uniform mat4 u_view;
void main() { gl_Position = u_view * vec4(a_pos, 1.0); }
`;

const GUIDE_FRAGMENT = `#version 300 es
precision highp float;
uniform vec4 u_color;
out vec4 outColor;
void main() { outColor = vec4(u_color.rgb * u_color.a, u_color.a); }
`;

// Line lists of the guides. Cloud: the circle of chroma 0.125 at L 0 and at L 0.5, the L axis,
// and twelve hue ticks on the base. Relief: the photo's frame at luma 0.
function guides(mode) {
  const lines = [];
  const circle = (y, r) => {
    for (let k = 0; k < 64; k++) {
      const a0 = (k / 64) * Math.PI * 2, a1 = ((k + 1) / 64) * Math.PI * 2;
      lines.push(Math.cos(a0) * r, y, Math.sin(a0) * r, Math.cos(a1) * r, y, Math.sin(a1) * r);
    }
  };
  if (mode === 'cloud') {
    circle(-1, 1);
    circle(0, 1);
    lines.push(0, -1, 0, 0, 1, 0);
    for (let k = 0; k < 12; k++) {
      const a = (k / 12) * Math.PI * 2;
      lines.push(Math.cos(a), -1, Math.sin(a), Math.cos(a) * 1.08, -1, Math.sin(a) * 1.08);
    }
  }
  return new Float32Array(lines);
}

function frameGuide(aspect) {
  const [x, z] = aspect > 1 ? [1, 1 / aspect] : [aspect, 1];
  const y = -0.3;
  return new Float32Array([-x, y, -z, x, y, -z, x, y, -z, x, y, z, x, y, z, -x, y, z, -x, y, z, -x, y, -z]);
}

export function compile(gl, vertexSource, fragmentSource) {
  const program = gl.createProgram();
  for (const [type, source] of [[gl.VERTEX_SHADER, vertexSource], [gl.FRAGMENT_SHADER, fragmentSource]]) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader) || 'scope shader failed');
    gl.attachShader(program, shader);
    gl.deleteShader(shader);
  }
  gl.bindAttribLocation(program, 0, 'a_pos');
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program) || 'scope link failed');
  return program;
}

/// Column-major 4x4: perspective (vertical field of view `fov`) times a camera orbiting the
/// origin at `distance`, turned by `yaw` around the vertical and tilted down by `pitch`.
export function orbitView(aspect, yaw, pitch, distance, fov = 0.7) {
  const f = 1 / Math.tan(fov / 2), near = 0.1, far = 20;
  const proj = [f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1, 0, 0, (2 * far * near) / (near - far), 0];
  const [cy, sy, cp, sp] = [Math.cos(yaw), Math.sin(yaw), Math.cos(pitch), Math.sin(pitch)];
  // Rows of the view rotation, pitch times yaw (a positive pitch shows the top), then the camera
  // pulled back along z.
  const r = [cy, 0, sy, sp * sy, cp, -sp * cy, -cp * sy, sp, cp * cy];
  const view = [r[0], r[3], r[6], 0, r[1], r[4], r[7], 0, r[2], r[5], r[8], 0, 0, 0, -distance, 1];
  const out = new Float32Array(16);
  for (let c = 0; c < 4; c++) for (let row = 0; row < 4; row++) {
    let sum = 0;
    for (let k = 0; k < 4; k++) sum += proj[k * 4 + row] * view[c * 4 + k];
    out[c * 4 + row] = sum;
  }
  return out;
}

/// One WebGL2 context drawing a 3D scope into `canvas`; null without WebGL2.
export function createScopeRenderer(canvas) {
  const gl = canvas.getContext('webgl2', { alpha: true, premultipliedAlpha: true, antialias: true, depth: false, stencil: false });
  if (!gl) return null;
  let data, guide;
  try {
    data = compile(gl, DATA_VERTEX, DATA_FRAGMENT);
    guide = compile(gl, GUIDE_VERTEX, GUIDE_FRAGMENT);
  } catch (error) {
    console.error(`[motion] scope: ${error.message}`);
    return null;
  }
  const at = (program, names) => Object.fromEntries(names.map((name) => [name, gl.getUniformLocation(program, name)]));
  const du = at(data, ['u_image', 'u_previous', 'u_mix', 'u_size', 'u_mode', 'u_stride', 'u_view', 'u_point', 'u_alpha', 'u_round']);
  const gu = at(guide, ['u_view', 'u_color']);
  const empty = gl.createVertexArray();
  const guideArray = gl.createVertexArray();
  const guideBuffer = gl.createBuffer();
  let texture = gl.createTexture();
  let previous = gl.createTexture();
  // The previous image can blend into the current one only at its size.
  let blendable = false;
  const image = { width: 0, height: 0 };
  for (const target of [texture, previous]) {
    gl.bindTexture(gl.TEXTURE_2D, target);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
  }

  /// Uploads an ImageBitmap, image or canvas; null clears it. `follows` keeps
  /// the image on screen as the one a draw's `blend` starts from.
  function setImage(source, follows = false) {
    if (gl.isContextLost()) return;
    const width = source?.width ?? 0;
    const height = source?.height ?? 0;
    blendable = follows && width === image.width && height === image.height && width > 0;
    if (blendable) [texture, previous] = [previous, texture];
    gl.bindTexture(gl.TEXTURE_2D, texture);
    if (source) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, source);
    image.width = width;
    image.height = height;
  }

  /// Draws `mode` ('cloud' or 'relief') seen from `view` (orbitView); `ink` is the guides'
  /// colour as [r, g, b] 0..1; `blend` 0..1 runs from the previous image to the current one.
  function draw(mode, view, ink, width, height, dpr, blend = 1) {
    if (gl.isContextLost()) return;
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    gl.viewport(0, 0, width, height);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    const lines = mode === 'cloud' ? guides('cloud') : frameGuide(image.width / Math.max(image.height, 1));
    gl.useProgram(guide);
    gl.bindVertexArray(guideArray);
    gl.bindBuffer(gl.ARRAY_BUFFER, guideBuffer);
    gl.bufferData(gl.ARRAY_BUFFER, lines, gl.DYNAMIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    gl.uniformMatrix4fv(gu.u_view, false, view);
    gl.uniform4f(gu.u_color, ink[0], ink[1], ink[2], 0.3);
    gl.drawArrays(gl.LINES, 0, lines.length / 3);
    if (!image.width) return;
    gl.useProgram(data);
    gl.bindVertexArray(empty);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.uniform1i(du.u_image, 0);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, previous);
    gl.uniform1i(du.u_previous, 1);
    gl.uniform1f(du.u_mix, blendable ? Math.min(1, Math.max(0, blend)) : 1);
    gl.activeTexture(gl.TEXTURE0);
    gl.uniform2i(du.u_size, image.width, image.height);
    gl.uniformMatrix4fv(du.u_view, false, view);
    if (mode === 'cloud') {
      gl.uniform1i(du.u_mode, 0);
      gl.uniform1f(du.u_point, 2.2 * dpr);
      gl.uniform1f(du.u_alpha, 0.55);
      gl.uniform1i(du.u_round, 1);
      gl.drawArrays(gl.POINTS, 0, image.width * image.height);
    } else {
      const stride = 3;
      const gw = Math.floor((image.width - 1) / stride) + 1, gh = Math.floor((image.height - 1) / stride) + 1;
      gl.uniform1i(du.u_stride, stride);
      gl.uniform1f(du.u_alpha, 0.85);
      gl.uniform1i(du.u_round, 0);
      gl.uniform1i(du.u_mode, 1);
      gl.drawArrays(gl.LINES, 0, gh * (gw - 1) * 2);
      gl.uniform1i(du.u_mode, 2);
      gl.drawArrays(gl.LINES, 0, gw * (gh - 1) * 2);
    }
  }

  function dispose() {
    gl.deleteProgram(data);
    gl.deleteProgram(guide);
    gl.deleteBuffer(guideBuffer);
    gl.deleteVertexArray(empty);
    gl.deleteVertexArray(guideArray);
    gl.deleteTexture(texture);
    gl.deleteTexture(previous);
    gl.getExtension('WEBGL_lose_context')?.loseContext();
  }

  return { canvas, gl, draw, setImage, dispose };
}
