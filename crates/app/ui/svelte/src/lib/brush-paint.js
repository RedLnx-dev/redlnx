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

const MIN_POINT_DISTANCE = 0.0004;
// Dab centres a quarter radius apart along the recorded points, each at the
// render's flow alpha (`retouch/brush.rs` `flow_alpha`): the overlay shows the
// mask the render makes.
const DAB_SPACING = 0.25;
// The brush trails the pointer on a string this long, in screen pixels: hand
// jitter shorter than it never reaches the recorded stroke, which every
// renderer then draws as recorded.
const STRING_PX = 10;

// Brush size step, multiplicative so small and large brushes move alike;
// applied per wheel turn (a trackpad sends many) or key press.
const SIZE_STEP = 1.06;

export function steppedSize(value, direction, event, min, max) {
  const unit = event?.deltaMode === 1 ? 3 : event?.deltaMode === 2 ? 1 : 100;
  const turns = event?.type === 'wheel' ? Math.min(4, Math.abs(event.deltaY) / unit) : 1;
  return Math.max(min, Math.min(max, value * SIZE_STEP ** (direction * turns)));
}

// Sizing the brush by dragging sideways: its circle stays where it was pressed
// and the edge follows the pointer. Radii are in screen pixels.
export function createBrushSizing() {
  let from = null;
  return {
    start(event, radius) {
      from = { pointerId: event.pointerId, x: event.clientX, radius };
    },
    // The radius under `event`, null when it is not the pointer that sizes.
    radius(event) {
      return from?.pointerId === event.pointerId ? Math.max(1, from.radius + event.clientX - from.x) : null;
    },
    stop() {
      from = null;
    },
    get active() {
      return from !== null;
    },
  };
}

export function pointerPressure(event) {
  return event.pointerType === 'pen' && event.pressure > 0
    ? Math.max(0, Math.min(1, event.pressure))
    : 1;
}

// How far, in screen pixels, a straight drag moves before it keeps to an axis.
const AXIS_PX = 4;

// `start`'s `screen` is the photo's on-screen size, where the string is
// measured; its `before` are points the stroke continues from (a straight
// line from the last of them to the press). While `straight()` holds, a drag
// keeps to the horizontal or vertical it first moves along.
export function createBrushDragSession({ onPoint, onCommit, straight }) {
  let stroke = null;
  let view = null;
  let brush = null;
  let pointer = null;
  let anchor = null;
  let axis = null;
  let held = false;

  function alongAxis(point) {
    const dx = (point.x - anchor.x) * (view?.width ?? 1);
    const dy = (point.y - anchor.y) * (view?.height ?? 1);
    axis ??= Math.hypot(dx, dy) > AXIS_PX ? (Math.abs(dx) >= Math.abs(dy) ? 'x' : 'y') : null;
    if (!axis) return { ...point, x: anchor.x, y: anchor.y };
    return axis === 'x' ? { ...point, y: anchor.y } : { ...point, x: anchor.x };
  }

  function record(point) {
    const previous = stroke.points.at(-1);
    if (Math.hypot(point.x - previous.x, point.y - previous.y) < MIN_POINT_DISTANCE) return;
    stroke = { ...stroke, points: [...stroke.points, point] };
    onPoint?.(stroke, previous, point);
  }

  return {
    start(spec, point, screen, before = []) {
      stroke = { ...spec, points: [...before, point] };
      view = screen;
      brush = pointer = anchor = point;
      axis = null;
      held = !!straight?.();
      onPoint?.(stroke, before.at(-1) ?? null, point);
    },
    sample(point) {
      if (!stroke) return;
      // Pressed during the drag, the axis starts where the brush is.
      const now = !!straight?.();
      if (now && !held) {
        anchor = brush;
        axis = null;
      }
      held = now;
      if (held) point = alongAxis(point);
      pointer = point;
      const gap = Math.hypot((point.x - brush.x) * (view?.width ?? 0), (point.y - brush.y) * (view?.height ?? 0));
      const pull = view ? 1 - STRING_PX / gap : 1;
      if (pull <= 0) return;
      // The pressure moves with the brush, so a lagging brush paints with the
      // pressure the pen had where the brush is.
      brush = {
        x: brush.x + (point.x - brush.x) * pull,
        y: brush.y + (point.y - brush.y) * pull,
        pressure: brush.pressure + (point.pressure - brush.pressure) * pull,
        timestamp: point.timestamp,
      };
      record(brush);
    },
    finish() {
      if (!stroke) return null;
      // The stroke ends where the pointer was released.
      if (pointer !== brush) record({ ...pointer, pressure: brush.pressure });
      const committed = stroke;
      stroke = null;
      return onCommit?.(committed) ?? committed;
    },
    cancel() {
      stroke = null;
    },
    get active() {
      return stroke !== null;
    },
  };
}

// The dabs each new point of a stroke adds: fed point by point, the same dabs
// as the whole stroke at once, so a live stroke is stamped incrementally.
export function createDabWalker(stroke, width, height) {
  const radius = Math.max(1, Number(stroke.size) * Math.min(width, height));
  const spacing = Math.max(1, radius * DAB_SPACING);
  let last = null;
  let toNext = spacing;
  return (point) => {
    const start = last;
    last = point;
    if (!start) return [point];
    const length = Math.hypot((point.x - start.x) * width, (point.y - start.y) * height);
    if (!length) return [];
    const dabs = [];
    let distance = toNext;
    for (; distance <= length; distance += spacing) {
      const f = distance / length;
      dabs.push({
        x: start.x + (point.x - start.x) * f,
        y: start.y + (point.y - start.y) * f,
        pressure: start.pressure + (point.pressure - start.pressure) * f,
      });
    }
    toNext = distance - length;
    return dabs;
  };
}

export function brushDabs(stroke, width, height) {
  return (stroke.points ?? []).flatMap(createDabWalker(stroke, width, height));
}

export function brushFlowAlpha(flow, pressure) {
  const coverage = Math.max(0, Math.min(1, Number(flow) / 100 * Number(pressure)));
  return 1 - Math.pow(1 - coverage, DAB_SPACING);
}
