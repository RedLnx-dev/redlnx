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

// Radial semi-axes are fractions of frame width and height, as the XMP stores
// them (`radius` the larger, `aspect_ratio` width over height); an on-screen
// circle has aspect frame height over width.

import { clampNumber as clamp } from '../../shared/utils.js';

export function radialAxes(data, content) {
  const radius = Number(data.radius ?? 0.3);
  const aspect = Math.max(0.01, Number(data.aspect_ratio ?? 1));
  const [x, y] = aspect >= 1 ? [radius, radius / aspect] : [radius * aspect, radius];
  return { x: x * content.width, y: y * content.height };
}

export function createGeometry(type, start, end, content, base) {
  if (type === 'Radial') {
    const dx = (end.x - start.x) * content.width;
    const dy = (end.y - start.y) * content.height;
    return {
      ...base,
      center_x: start.x,
      center_y: start.y,
      aspect_ratio: content.height / content.width,
      radius: clamp(Math.hypot(dx, dy) / Math.min(content.width, content.height), 0.01, 1),
      angle: angle(dx, dy),
    };
  }
  return linearSpan({ ...base, start_x: start.x, start_y: start.y, end_x: end.x, end_y: end.y }, content);
}

export function moveGeometryHandle(type, handle, point, content, base, start = null) {
  if (type === 'Linear') {
    if (handle === 'center') {
      const origin = start ?? { x: (base.start_x + base.end_x) / 2, y: (base.start_y + base.end_y) / 2 };
      const dx = point.x - origin.x;
      const dy = point.y - origin.y;
      return { ...base, start_x: base.start_x + dx, end_x: base.end_x + dx, start_y: base.start_y + dy, end_y: base.end_y + dy };
    }
    if (handle === 'start') {
      const end = fadeEnd(base);
      return linearSpan({ ...base, start_x: point.x, start_y: point.y, end_x: end.x, end_y: end.y }, content);
    }
    return linearSpan({ ...base, end_x: point.x, end_y: point.y }, content);
  }
  if (handle === 'center') return { ...base, center_x: point.x, center_y: point.y };
  const dx = (point.x - base.center_x) * content.width;
  const dy = (point.y - base.center_y) * content.height;
  if (handle === 'turn') return { ...base, angle: angle(dx, dy) };
  // The whole ellipse grows with its distance from the centre, its shape kept.
  if (handle === 'scale') {
    const from = Math.hypot((start.x - base.center_x) * content.width, (start.y - base.center_y) * content.height);
    return from > 0 ? { ...base, radius: clamp(Number(base.radius ?? 0.3) * Math.hypot(dx, dy) / from, 0.01, 1) } : base;
  }
  // One semi-axis follows its handle along the turned ellipse, the other
  // stays: the shape is the two.
  const radians = Number(base.angle ?? 0) * Math.PI / 180;
  const along = dx * Math.cos(radians) + dy * Math.sin(radians);
  const across = dy * Math.cos(radians) - dx * Math.sin(radians);
  const axes = radialAxes(base, { width: 1, height: 1 });
  const x = handle === 'width' ? clamp(Math.abs(along) / content.width, 0.005, 1) : axes.x;
  const y = handle === 'height' ? clamp(Math.abs(across) / content.height, 0.005, 1) : axes.y;
  return { ...base, radius: clamp(Math.max(x, y), 0.01, 1), aspect_ratio: x / y };
}

export function geometryHandles(type, data, content, turnGap = 0) {
  if (!content || !data) return null;
  if (type === 'Linear') {
    const end = fadeEnd(data);
    return {
      center: screenPoint((data.start_x + end.x) / 2, (data.start_y + end.y) / 2, content),
      start: screenPoint(data.start_x, data.start_y, content),
      end: screenPoint(end.x, end.y, content),
    };
  }
  // Ellipse rotated by its angle (degrees, clockwise on screen, as rendered):
  // width and height handles on its axes, the size handle between them, and
  // the rotation handle past the width.
  const center = screenPoint(data.center_x, data.center_y, content);
  const axes = radialAxes(data, content);
  const degrees = Number(data.angle ?? 0);
  const radians = degrees * Math.PI / 180;
  const [cos, sin] = [Math.cos(radians), Math.sin(radians)];
  const [along, across] = [axes.x * Math.SQRT1_2, axes.y * Math.SQRT1_2];
  return {
    center,
    axes,
    degrees,
    width: { x: center.x + cos * axes.x, y: center.y + sin * axes.x },
    height: { x: center.x - sin * axes.y, y: center.y + cos * axes.y },
    scale: { x: center.x + cos * along - sin * across, y: center.y + sin * along + cos * across },
    turn: { x: center.x + cos * (axes.x + turnGap), y: center.y + sin * (axes.x + turnGap) },
  };
}

/// The resize cursor for dragging along a screen direction (degrees,
/// clockwise): `ew`, `nwse`, `ns` or `nesw`.
export function resizeCursor(degrees) {
  const d = ((degrees % 180) + 180) % 180;
  return d < 22.5 || d >= 157.5 ? 'ew' : d < 67.5 ? 'nwse' : d < 112.5 ? 'ns' : 'nesw';
}

// The renderer fades from `start` over `width` (per-axis fractions) and takes
// only the direction from the end point, so dragging an end sets both.
function linearSpan(data, content) {
  const dx = (data.end_x - data.start_x) * content.width;
  const dy = (data.end_y - data.start_y) * content.height;
  return {
    ...data,
    width: clamp(Math.hypot(data.end_x - data.start_x, data.end_y - data.start_y), 0.05, 1),
    angle: angle(dx, dy),
  };
}

// Fade end (and end handle): `width` along the gradient, whatever the stored
// end point's distance.
function fadeEnd(data) {
  const length = Math.hypot(data.end_x - data.start_x, data.end_y - data.start_y);
  if (!length) return { x: data.end_x, y: data.end_y };
  const scale = clamp(Number(data.width ?? 0.5), 0.05, 1) / length;
  return {
    x: data.start_x + (data.end_x - data.start_x) * scale,
    y: data.start_y + (data.end_y - data.start_y) * scale,
  };
}

function screenPoint(x, y, content) {
  return {
    x: content.x + Number(x) * content.width,
    y: content.y + Number(y) * content.height,
  };
}

function angle(dx, dy) {
  return Math.atan2(dy, dx) * 180 / Math.PI;
}
