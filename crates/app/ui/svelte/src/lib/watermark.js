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

export const WATERMARK_ANCHORS = Object.freeze([
  'top_left',
  'top_center',
  'top_right',
  'middle_left',
  'center',
  'middle_right',
  'bottom_left',
  'bottom_center',
  'bottom_right',
]);

export const LAYER_KINDS = Object.freeze(['text', 'image']);

export const EMBEDDED_FONT = 'RedLnx (embedded)';

const DEFAULT_OFFSET = 3;

const CENTRED_AXES = Object.freeze({
  top_left: [false, false],
  top_center: [true, false],
  top_right: [false, false],
  middle_left: [false, true],
  center: [true, true],
  middle_right: [false, true],
  bottom_left: [false, false],
  bottom_center: [true, false],
  bottom_right: [false, false],
});

export const DEFAULT_PLACEMENT = Object.freeze({
  anchor: 'bottom_right',
  offsetX: DEFAULT_OFFSET,
  offsetY: DEFAULT_OFFSET,
  scale: 15,
  opacity: 100,
});

const percent = (value, fallback, min = 0, max = 100) => {
  const number = Number(value);
  if (!Number.isFinite(number)) return fallback;
  return Math.min(max, Math.max(min, Math.round(number)));
};

/// Offset that snaps a layer to an anchor (zero centred, default gap on an edge).
/// Must match `WatermarkPlacement::snap_offset` or a snap moves on export.
export function snapOffset(anchor) {
  const [x, y] = CENTRED_AXES[anchor] ?? CENTRED_AXES.bottom_right;
  return { offsetX: x ? 0 : DEFAULT_OFFSET, offsetY: y ? 0 : DEFAULT_OFFSET };
}

/// Canvas drag to placement numbers: the inverse of `axis()` in
/// `render/src/watermark/mod.rs`. Edge-aligned axes measure inward (dragging right
/// shrinks a right-anchored offset); centred axes are signed from the middle.
export function draggedPlacement(placement, deltaXPercent, deltaYPercent) {
  const clean = normalizePlacement(placement);
  const [centredX, centredY] = CENTRED_AXES[clean.anchor] ?? CENTRED_AXES.bottom_right;
  const inward = (anchor, axis) =>
    axis === 'x' ? anchor.endsWith('_right') : anchor.startsWith('bottom_');
  const signX = centredX ? 1 : inward(clean.anchor, 'x') ? -1 : 1;
  const signY = centredY ? 1 : inward(clean.anchor, 'y') ? -1 : 1;
  return {
    ...clean,
    offsetX: percent(clean.offsetX + signX * deltaXPercent, clean.offsetX, -100, 100),
    offsetY: percent(clean.offsetY + signY * deltaYPercent, clean.offsetY, -100, 100),
  };
}

export function normalizePlacement(raw) {
  const saved = raw ?? {};
  const anchor = WATERMARK_ANCHORS.includes(saved.anchor)
    ? saved.anchor
    : DEFAULT_PLACEMENT.anchor;
  const snap = snapOffset(anchor);
  return {
    anchor,
    offsetX: percent(saved.offsetX, snap.offsetX, -100, 100),
    offsetY: percent(saved.offsetY, snap.offsetY, -100, 100),
    scale: percent(saved.scale, DEFAULT_PLACEMENT.scale, 1),
    opacity: percent(saved.opacity, DEFAULT_PLACEMENT.opacity),
  };
}

export function normalizeLayer(raw) {
  const saved = raw ?? {};
  const kind = LAYER_KINDS.includes(saved.kind) ? saved.kind : 'text';
  return {
    kind,
    template: typeof saved.template === 'string' ? saved.template : '© {year} {copyright}',
    reference: typeof saved.reference === 'string' ? saved.reference.trim() : '',
    font: typeof saved.font === 'string' && saved.font ? saved.font : EMBEDDED_FONT,
    ink: Array.isArray(saved.ink) && saved.ink.length === 3 ? saved.ink.map(Number) : null,
    outline: saved.outline !== false,
    placement: normalizePlacement(saved.placement),
  };
}

export function normalizeDefinition(raw) {
  const saved = raw ?? {};
  return {
    name: typeof saved.name === 'string' ? saved.name : '',
    layers: (Array.isArray(saved.layers) ? saved.layers : []).map(normalizeLayer),
  };
}

export function newTextLayer() {
  return normalizeLayer({ kind: 'text' });
}

export function newImageLayer(reference = '') {
  return normalizeLayer({ kind: 'image', reference, placement: { scale: 12 } });
}

export function layerIndex(index, count) {
  return Math.max(0, Math.min(Math.trunc(index) || 0, count - 1));
}

/// Returns `active` with the stack: reads clamp through `layerIndex` but writes do
/// not, so a recomputed index could write past the end silently.
export function withLayerAdded(layers, kind) {
  const next = [...layers, kind === 'image' ? newImageLayer() : newTextLayer()];
  return { layers: next, active: next.length - 1 };
}

export function withLayerRemoved(layers, index) {
  const at = layerIndex(index, layers.length);
  const next = layers.filter((_, position) => position !== at);
  return { layers: next, active: layerIndex(at, next.length) };
}

export function withLayerMoved(layers, from, to) {
  const at = layerIndex(from, layers.length);
  const target = layerIndex(to, layers.length);
  if (at === target) return { layers, active: at };
  const next = [...layers];
  next.splice(target, 0, ...next.splice(at, 1));
  return { layers: next, active: target };
}

/// A thumbnail identifies the art, so a portrait REPLACES the layer's placement:
/// a 12% logo in a corner is a few pixels at thumbnail size.
const PORTRAIT_SCALE = 78;

export function portraitOf(layer) {
  return {
    name: '',
    layers: [
      {
        ...normalizeLayer(layer),
        placement: { anchor: 'center', offsetX: 0, offsetY: 0, scale: PORTRAIT_SCALE, opacity: 100 },
      },
    ],
  };
}

export function assetPortrait(reference) {
  return portraitOf(newImageLayer(reference));
}

function toWirePlacement(placement) {
  const clean = normalizePlacement(placement);
  return {
    anchor: clean.anchor,
    offset: [clean.offsetX / 100, clean.offsetY / 100],
    opacity: clean.opacity / 100,
    scale: clean.scale / 100,
  };
}

function fromWirePlacement(placement) {
  const offset = Array.isArray(placement?.offset) ? placement.offset : [];
  return normalizePlacement({
    anchor: placement?.anchor,
    offsetX: Number(offset[0]) * 100,
    offsetY: Number(offset[1]) * 100,
    opacity: Number(placement?.opacity) * 100,
    scale: Number(placement?.scale) * 100,
  });
}

export function toWireDefinition(definition) {
  const clean = normalizeDefinition(definition);
  return {
    name: clean.name.trim(),
    layers: clean.layers.map((layer) => ({
      art:
        layer.kind === 'text'
          ? {
              kind: 'text',
              template: layer.template,
              font: layer.font === EMBEDDED_FONT ? null : layer.font,
              ink: layer.ink,
              outline: layer.outline,
            }
          : { kind: 'image', reference: layer.reference },
      placement: toWirePlacement(layer.placement),
    })),
  };
}

export function fromWireDefinition(wire) {
  return normalizeDefinition({
    name: wire?.name,
    layers: (Array.isArray(wire?.layers) ? wire.layers : []).map((layer) => ({
      kind: layer?.art?.kind,
      template: layer?.art?.template,
      reference: layer?.art?.reference,
      font: layer?.art?.font ?? EMBEDDED_FONT,
      ink: layer?.art?.ink ?? null,
      outline: layer?.art?.outline,
      placement: fromWirePlacement(layer?.placement),
    })),
  });
}

export function layerLabel(layer, tr) {
  const clean = normalizeLayer(layer);
  if (clean.kind === 'image') {
    return clean.reference || tr('post.watermarkLayerImageEmpty');
  }
  return clean.template.trim() || tr('post.watermarkLayerTextEmpty');
}

/// Same mark = same layers, name ignored (migration folds duplicates on this).
export function sameMark(left, right) {
  const strip = (definition) => JSON.stringify(toWireDefinition(definition).layers);
  return strip(left) === strip(right);
}
