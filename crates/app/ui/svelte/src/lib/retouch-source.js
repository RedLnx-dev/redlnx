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

const clamp = (value, low = 0, high = 1) => Math.max(low, Math.min(high, value));
export const clampPoint = (point) => ({ x: clamp(point.x), y: clamp(point.y) });

// Spots are stored on the uncropped canvas, as masks are, and edited on the
// display. `frame` holds the renderer's projective maps (`retouch_frame`) and
// the canvas and display sizes; the radius is the length of one radius along x
// at the centre, as the renderer measures it.
function project(m, p) {
  const w = m[2][0] * p.x + m[2][1] * p.y + m[2][2];
  return { x: (m[0][0] * p.x + m[0][1] * p.y + m[0][2]) / w, y: (m[1][0] * p.x + m[1][1] * p.y + m[1][2]) / w };
}

function mapSpot(spot, m, from, to) {
  const center = project(m, spot.center);
  const probe = project(m, { x: spot.center.x + spot.radius * Math.min(from.width, from.height) / from.width, y: spot.center.y });
  const radius = Math.hypot((probe.x - center.x) * to.width, (probe.y - center.y) * to.height) / Math.min(to.width, to.height);
  const point = (p) => ({ ...p, ...project(m, p) });
  return {
    ...spot, center, radius, source_point: project(m, spot.source_point),
    source_quad: spot.source_quad?.map(point) ?? null,
    ...(spot.stroke ? { stroke: { ...spot.stroke, points: spot.stroke.points.map(point) } } : {}),
  };
}

export const toDisplay = (spot, frame) => mapSpot(spot, frame.to_display, frame.canvas, frame.display);
export const toCanvas = (spot, frame) => mapSpot(spot, frame.to_canvas, frame.display, frame.canvas);

export function sourceQuad(center, radius, width, height) {
  const size = Math.min(width, height);
  const rx = radius * size / Math.max(1, width);
  const ry = radius * size / Math.max(1, height);
  // Keep the initial patch square, including at the image edge. Sampling clamps
  // outside the image; clipping individual corners would deform the source.
  return [
    { x: center.x - rx, y: center.y - ry },
    { x: center.x + rx, y: center.y - ry },
    { x: center.x + rx, y: center.y + ry },
    { x: center.x - rx, y: center.y + ry },
  ];
}

export function quadCenter(quad) {
  // The projective image of the square's center is the diagonal intersection.
  const [a, b, c, d] = quad;
  const u = { x: c.x - a.x, y: c.y - a.y };
  const v = { x: d.x - b.x, y: d.y - b.y };
  const det = u.x * v.y - u.y * v.x;
  if (Math.abs(det) < 1e-8) return clampPoint({
    x: quad.reduce((sum, p) => sum + p.x, 0) / 4,
    y: quad.reduce((sum, p) => sum + p.y, 0) / 4,
  });
  const t = ((b.x - a.x) * v.y - (b.y - a.y) * v.x) / det;
  return clampPoint({ x: a.x + t * u.x, y: a.y + t * u.y });
}

export function withSourceMode(spot, mode, width, height) {
  return {
    ...spot, source_mode: mode,
    source_quad: mode === 'perspective'
      ? (spot.source_quad ?? sourceQuad(spot.source_point, spot.radius, width, height)) : null,
  };
}

/// Red eye and Remove correct in place, without a source.
export const inPlace = (mode) => mode === 'red_eye' || mode === 'remove';

// In place, the engine ignores the source, so keep it on the target.
export function withMode(spot, mode) {
  return inPlace(mode)
    ? { ...spot, mode, source_point: spot.center, source_mode: 'independent', source_quad: null }
    : { ...spot, mode };
}

/// Detected pupils as new red-eye spots, skipping any already inside an enabled
/// red-eye correction so repeated detection does not stack duplicates.
export function redEyeSpots(spots, found, width, height, makeId) {
  const size = Math.min(width, height);
  const added = [];
  for (const eye of found) {
    const center = clampPoint(eye);
    const covered = [...spots, ...added].some((spot) => spot.enabled && spot.mode === 'red_eye'
      && Math.hypot((spot.center.x - center.x) * width, (spot.center.y - center.y) * height) <= spot.radius * size);
    if (!covered) added.push({
      id: makeId(), enabled: true, center, source_point: center, radius: eye.radius,
      feather: 0.25, opacity: 1, mode: 'red_eye', source_mode: 'independent', source_quad: null,
    });
  }
  return added;
}

export function alignedSource(spots, center) {
  const anchor = spots.findLast((spot) => spot.enabled && spot.source_mode === 'aligned');
  return anchor ? clampPoint({
    x: center.x + anchor.source_point.x - anchor.center.x,
    y: center.y + anchor.source_point.y - anchor.center.y,
  }) : null;
}

export function moveRetouch(spot, handle, start, point) {
  const aligned = (spot.mode === 'clone' && spot.source_mode === 'aligned') || inPlace(spot.mode);
  let dx = point.x - start.x;
  let dy = point.y - start.y;
  if (Number.isInteger(handle)) {
    const quad = spot.source_quad.map((p, index) => index === handle
      ? clampPoint({ x: p.x + dx, y: p.y + dy }) : { ...p });
    return { ...spot, source_quad: quad, source_point: quadCenter(quad) };
  }
  const moving = handle === 'center' ? spot.center : spot.source_point;
  const points = handle === 'center'
    ? [spot.center, ...(spot.stroke?.points ?? []), ...(aligned ? [spot.source_point] : [])]
    : [moving];
  // Clamp the shared delta, not each endpoint, so aligned offsets survive edges.
  dx = clamp(dx, -Math.min(...points.map((p) => p.x)), 1 - Math.max(...points.map((p) => p.x)));
  dy = clamp(dy, -Math.min(...points.map((p) => p.y)), 1 - Math.max(...points.map((p) => p.y)));
  const translate = (p) => ({ x: p.x + dx, y: p.y + dy });
  const next = { ...spot, [handle]: translate(moving) };
  if (handle === 'center' && spot.stroke) next.stroke = {
    ...spot.stroke, points: spot.stroke.points.map((p) => ({ ...p, ...translate(p) })),
  };
  if (handle === 'center' && aligned) next.source_point = translate(spot.source_point);
  if (handle === 'source_point' && spot.source_quad) next.source_quad = spot.source_quad.map(translate);
  return next;
}

export function hitRetouch(spots, activeId, point, rect) {
  const distance = (p) => Math.hypot((p.x - point.x) * rect.width, (p.y - point.y) * rect.height);
  const active = spots.find((spot) => spot.id === activeId);
  if (active?.enabled && inPlace(active.mode)) {
    const radius = active.radius * Math.min(rect.width, rect.height);
    if (distance(active.center) <= (active.stroke ? 9 : Math.max(9, radius))) return { spot: active, handle: 'center' };
  } else if (active?.enabled) {
    if (active.source_mode === 'perspective' && active.source_quad) {
      const corner = active.source_quad.findIndex((p) => distance(p) <= 9);
      if (corner >= 0) return { spot: active, handle: corner };
    }
    if (distance(active.source_point) <= 9) return { spot: active, handle: 'source_point' };
    const radius = active.radius * Math.min(rect.width, rect.height);
    if (distance(active.center) > 9 && Math.abs(distance(active.source_point) - radius) <= 6) {
      return { spot: active, handle: 'source_point' };
    }
    if (distance(active.center) <= (active.stroke ? 9 : Math.max(9, radius))) {
      return { spot: active, handle: 'center' };
    }
  }
  const spot = spots.findLast((entry) => entry.enabled && distance(entry.center) <= 9);
  return spot ? { spot, handle: 'center' } : null;
}
