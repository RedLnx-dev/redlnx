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

// The model of a print sheet: its settings, always made valid here, and where
// every photo stands on every page. All lengths are in millimetres.

import { arrange } from './arrange.js';
import { PAPERS, POINT_MM, roundMm } from './units.js';

export const MIN_CELL_MM = 5;
export const MAX_CELLS = 20;
const TITLE_MM = 5;
const FOOT_MM = 2.8;
/// From one baseline to the next, over the size of the text.
const LINE_HEIGHT = 1.3;
const TEXT_GAP_MM = 1.2;
const HAIRLINE_MM = 0.1;
const MARK_MM = 5;
const MARK_GAP_MM = 1.5;
const MAT_LINE_MM = 0.25;

export const SIDES = Object.freeze(['top', 'right', 'bottom', 'left']);
export const CAPTIONS = Object.freeze(['name', 'date', 'title', 'text', 'camera', 'rating', 'custom']);
export const DPIS = Object.freeze([240, 300, 360, 600]);
export const MEDIA = Object.freeze(['matte', 'glossy', 'highGloss', 'canvas', 'newsprint', 'screen']);
export const AMOUNTS = Object.freeze(['off', 'low', 'standard', 'medium', 'high', 'maximum']);

const clamp = (value, low, high) => Math.min(high, Math.max(low, value));
const number = (value, low, high, fallback) => (Number.isFinite(value) ? clamp(value, low, high) : fallback);
const flag = (value, fallback = false) => (typeof value === 'boolean' ? value : fallback);
const text = (value) => (typeof value === 'string' ? value : '');
const oneOf = (value, choices, fallback) => (choices.includes(value) ? value : fallback);
const colour = (value, fallback) => (/^#[0-9a-f]{6}$/i.test(value ?? '') ? value.toLowerCase() : fallback);

function normalizeCell(cell, index) {
  return {
    id: text(cell?.id) || `cell-${index}`,
    page: Math.round(number(cell?.page, 0, 499, 0)),
    x: number(cell?.x, -2000, 2000, 0),
    y: number(cell?.y, -2000, 2000, 0),
    width: number(cell?.width, MIN_CELL_MM, 2000, 90),
    height: number(cell?.height, MIN_CELL_MM, 2000, 130),
    turn: Math.round(number(cell?.turn, 0, 3, 0)),
    locked: flag(cell?.locked),
    photo: text(cell?.photo) || null,
    crop: normalizeCrop(cell?.crop),
    fill: typeof cell?.fill === 'boolean' ? cell.fill : null,
  };
}

/// The part of a photo that fills its place: how much larger than needed, and
/// where the rest is cut, 0 to 1 from the start and the top.
export function normalizeCrop(crop) {
  return { zoom: number(crop?.zoom, 1, 8, 1), x: number(crop?.x, 0, 1, 0.5), y: number(crop?.y, 0, 1, 0.5) };
}

/// Settings from anything: what is missing or wrong takes its default.
export function normalizeSettings(raw) {
  const { paper, margins, grid, photo, frame, caption, page, plate, output, guides } = raw ?? {};
  const settings = {
    layout: text(raw?.layout),
    kind: oneOf(raw?.kind, ['grid', 'package', 'free'], 'grid'),
    unit: oneOf(raw?.unit, ['mm', 'cm', 'in', 'pt'], 'mm'),
    paper: {
      id: paper?.id === 'custom' || PAPERS[paper?.id] ? paper.id : 'a4',
      width: number(paper?.width, 20, 2000, 210),
      height: number(paper?.height, 20, 2000, 297),
      landscape: flag(paper?.landscape),
    },
    margins: {
      ...Object.fromEntries(SIDES.map((side) => [side, number(margins?.[side], 0, 1000, 10)])),
      linked: flag(margins?.linked, true),
    },
    grid: {
      rows: Math.round(number(grid?.rows, 1, MAX_CELLS, 1)),
      columns: Math.round(number(grid?.columns, 1, MAX_CELLS, 1)),
      gapX: number(grid?.gapX, 0, 500, 5),
      gapY: number(grid?.gapY, 0, 500, 5),
      linked: flag(grid?.linked, true),
      square: flag(grid?.square),
    },
    cells: Array.isArray(raw?.cells) ? raw.cells.slice(0, 500).map(normalizeCell) : [],
    photo: { fill: flag(photo?.fill), rotate: flag(photo?.rotate), repeat: flag(photo?.repeat) },
    frame: {
      outline: {
        on: flag(frame?.outline?.on),
        colour: colour(frame?.outline?.colour, '#000000'),
        width: number(frame?.outline?.width, 0.05, 20, 0.35),
      },
      border: {
        on: flag(frame?.border?.on),
        colour: colour(frame?.border?.colour, '#ffffff'),
        width: number(frame?.border?.width, 0.1, 100, 3),
      },
      mat: {
        on: flag(frame?.mat?.on),
        colour: colour(frame?.mat?.colour, '#efebe2'),
        width: number(frame?.mat?.width, 1, 200, 12),
        bottom: number(frame?.mat?.bottom, 0, 200, 0),
        line: flag(frame?.mat?.line),
        lineColour: colour(frame?.mat?.lineColour, '#8c8474'),
      },
    },
    caption: {
      ...Object.fromEntries(CAPTIONS.map((kind) => [kind, flag(caption?.[kind])])),
      template: text(caption?.template),
      size: number(caption?.size, 4, 36, 8),
    },
    page: {
      background: colour(page?.background, '#ffffff'),
      title: text(page?.title),
      numbers: flag(page?.numbers),
      info: flag(page?.info),
      marks: flag(page?.marks),
    },
    plate: {
      on: flag(plate?.on),
      kind: oneOf(plate?.kind, ['text', 'image'], 'text'),
      text: text(plate?.text),
      image: text(plate?.image),
      colour: colour(plate?.colour, '#000000'),
      x: number(plate?.x, 0, 1, 0.5),
      y: number(plate?.y, 0, 1, 0.95),
      width: number(plate?.width, 0.02, 1, 0.3),
      opacity: number(plate?.opacity, 0.05, 1, 1),
      turn: Math.round(number(plate?.turn, 0, 3, 0)),
      behind: flag(plate?.behind),
      each: flag(plate?.each),
    },
    watermark: text(raw?.watermark),
    output: {
      dpi: output?.dpi === 'native' ? 'native' : oneOf(output?.dpi, DPIS, 300),
      sharpen: oneOf(output?.sharpen, AMOUNTS, 'off'),
      media: oneOf(output?.media, MEDIA, 'glossy'),
      profile: text(output?.profile),
      intent: oneOf(output?.intent, ['relative', 'perceptual'], 'relative'),
      blackPoint: flag(output?.blackPoint, true),
      embed: flag(output?.embed, true),
      brightness: Math.round(number(output?.brightness, -50, 50, 0)),
      contrast: Math.round(number(output?.contrast, -50, 50, 0)),
      quality: Math.round(number(output?.quality, 60, 100, 95)),
    },
    guides: {
      rulers: flag(guides?.rulers, true),
      margins: flag(guides?.margins, true),
      cells: flag(guides?.cells, true),
      sizes: flag(guides?.sizes),
    },
  };
  return constrain(settings);
}

export function pageSize({ paper }) {
  const [short, long] = PAPERS[paper.id] ?? [
    Math.min(paper.width, paper.height),
    Math.max(paper.width, paper.height),
  ];
  return paper.landscape ? { width: long, height: short } : { width: short, height: long };
}

/// Captions stand under the photos of a grid and of a free page: the prints of
/// a package are cut to their size.
export const captionLines = (settings) =>
  settings.kind === 'package' ? 0 : CAPTIONS.filter((kind) => settings.caption[kind]).length;

const captionSize = ({ caption }) => caption.size * POINT_MM;
const captionBand = (settings) => {
  const lines = captionLines(settings);
  return lines ? TEXT_GAP_MM + lines * captionSize(settings) * LINE_HEIGHT : 0;
};
const titleBand = ({ page }) => (page.title.trim() ? TITLE_MM * LINE_HEIGHT + TEXT_GAP_MM : 0);
const footBand = ({ page }) => (page.numbers || page.info ? FOOT_MM * LINE_HEIGHT + TEXT_GAP_MM : 0);

/// The page inside its margins, less the title and the foot.
export function contentArea(settings) {
  const { width, height } = pageSize(settings);
  const { top, right, bottom, left } = settings.margins;
  const head = titleBand(settings);
  return {
    x: left,
    y: top + head,
    width: width - left - right,
    height: height - top - bottom - head - footBand(settings),
  };
}

// One axis of the grid made to fit: the spacing gives way first, then the
// margins, then the number of cells.
function fitAxis({ size, before, after, bands, gap, count, least }) {
  let cells = count;
  while (cells > 1 && size - bands < cells * least) cells -= 1;
  const free = Math.max(0, size - bands - cells * least);
  const margins = before + after;
  const shrink = margins > free ? free / margins : 1;
  const left = free - margins * shrink;
  return {
    count: cells,
    before: before * shrink,
    after: after * shrink,
    gap: cells > 1 ? Math.min(gap, left / (cells - 1)) : gap,
  };
}

/// The nearest settings a page can hold.
export function constrain(settings) {
  const { width, height } = pageSize(settings);
  const { margins, grid } = settings;
  const across = fitAxis({
    size: width,
    before: margins.left,
    after: margins.right,
    bands: 0,
    gap: grid.gapX,
    count: settings.kind === 'grid' ? grid.columns : 1,
    least: MIN_CELL_MM,
  });
  const down = fitAxis({
    size: height,
    before: margins.top,
    after: margins.bottom,
    bands: titleBand(settings) + footBand(settings),
    gap: grid.gapY,
    count: settings.kind === 'grid' ? grid.rows : 1,
    least: MIN_CELL_MM + (settings.kind === 'grid' ? captionBand(settings) : 0),
  });
  return {
    ...settings,
    margins: {
      ...margins,
      left: roundMm(across.before),
      right: roundMm(across.after),
      top: roundMm(down.before),
      bottom: roundMm(down.after),
    },
    grid: settings.kind === 'grid'
      ? { ...grid, columns: across.count, rows: down.count, gapX: roundMm(across.gap), gapY: roundMm(down.gap) }
      : grid,
  };
}

/// The size of a slot of the grid, caption left out.
export function slotSize(settings) {
  const area = contentArea(settings);
  const { rows, columns, gapX, gapY } = settings.grid;
  return {
    width: (area.width - gapX * (columns - 1)) / columns,
    height: (area.height - gapY * (rows - 1)) / rows - captionBand(settings),
  };
}

/// The size of a photo's cell in the grid.
export function cellSize(settings) {
  const slot = slotSize(settings);
  const side = Math.min(slot.width, slot.height);
  return settings.grid.square ? { width: side, height: side } : slot;
}

export function withMargin(settings, side, value) {
  const sides = settings.margins.linked ? SIDES : [side];
  const margins = { ...settings.margins, ...Object.fromEntries(sides.map((name) => [name, Math.max(0, value)])) };
  return constrain({ ...settings, layout: '', margins });
}

export function withGap(settings, axis, value) {
  const gap = Math.max(0, value);
  const grid = { ...settings.grid, ...(settings.grid.linked ? { gapX: gap, gapY: gap } : { [axis]: gap }) };
  return constrain({ ...settings, layout: '', grid });
}

export const withCount = (settings, axis, value) =>
  constrain({ ...settings, layout: '', grid: { ...settings.grid, [axis]: clamp(Math.round(value), 1, MAX_CELLS) } });

/// A cell of another size: the spacing takes up the difference, or the two
/// margins when there is one cell across.
export function withCell(settings, axis, value) {
  const wide = axis === 'width';
  const count = wide ? settings.grid.columns : settings.grid.rows;
  const [first, last, gap] = wide ? ['left', 'right', 'gapX'] : ['top', 'bottom', 'gapY'];
  const change = slotSize(settings)[axis] - Math.max(MIN_CELL_MM, value);
  if (count > 1) {
    const grid = { ...settings.grid, linked: false, [gap]: Math.max(0, settings.grid[gap] + (change * count) / (count - 1)) };
    return constrain({ ...settings, layout: '', grid });
  }
  const { margins } = settings;
  const both = Math.max(0, margins[first] + margins[last] + change);
  const share = margins[first] + margins[last] ? margins[first] / (margins[first] + margins[last]) : 0.5;
  return constrain({
    ...settings,
    layout: '',
    margins: { ...margins, linked: false, [first]: both * share, [last]: both * (1 - share) },
  });
}

const NO_FRAME = { outline: { on: false }, border: { on: false }, mat: { on: false } };
const NO_CAPTION = Object.fromEntries(CAPTIONS.map((kind) => [kind, false]));

const evenMargins = (value) => ({ top: value, right: value, bottom: value, left: value, linked: true });

function contactSheet({ short, width, height, landscape }, cell, least, margin, gap) {
  const across = clamp(Math.round(short / cell), least, 12);
  const side = short / across;
  const along = clamp(Math.round((Math.max(width, height) / side) * 0.9), 1, MAX_CELLS);
  return {
    kind: 'grid',
    margins: evenMargins(short * margin),
    grid: {
      rows: landscape ? across : along,
      columns: landscape ? along : across,
      gapX: short * gap,
      gapY: short * gap,
      linked: true,
    },
    photo: { fill: false, rotate: false },
    caption: { name: true, size: cell > 40 ? 7 : 5 },
  };
}

// One large place over two small ones, or beside them.
function freePage({ short, width, height, landscape }) {
  const margin = short * 0.06;
  const gap = short * 0.03;
  const across = width - 2 * margin;
  const down = height - 2 * margin;
  const large = landscape ? { width: (across - gap) * 0.64, height: down } : { width: across, height: (down - gap) * 0.62 };
  const small = landscape
    ? { width: across - gap - large.width, height: (down - gap) / 2 }
    : { width: (across - gap) / 2, height: down - gap - large.height };
  const x = landscape ? margin + large.width + gap : margin;
  const y = landscape ? margin : margin + large.height + gap;
  const next = landscape ? { x, y: y + small.height + gap } : { x: x + small.width + gap, y };
  return {
    kind: 'free',
    margins: evenMargins(margin),
    grid: { gapX: gap, gapY: gap, linked: true },
    photo: { fill: true, rotate: false },
    cells: [{ x: margin, y: margin, ...large }, { x, y, ...small }, { ...next, ...small }],
  };
}

const packageOf = (short, margin, sizes) => ({
  kind: 'package',
  margins: evenMargins(short * margin),
  grid: { gapX: 2, gapY: 2, linked: true },
  photo: { fill: true, rotate: true },
  sizes,
});

/// The layouts the workspace comes with, each cut for the paper in use.
const BUILT_INS = {
  full: () => ({ kind: 'grid', margins: evenMargins(0), grid: { rows: 1, columns: 1 }, photo: { fill: true, rotate: true } }),
  border: ({ short }) => ({
    kind: 'grid',
    margins: evenMargins(short * 0.06),
    grid: { rows: 1, columns: 1 },
    photo: { fill: false, rotate: true },
  }),
  fineArt: ({ short }) => ({
    kind: 'grid',
    margins: { top: short * 0.14, right: short * 0.14, left: short * 0.14, bottom: short * 0.28, linked: false },
    grid: { rows: 1, columns: 1 },
    photo: { fill: false, rotate: false },
  }),
  two: ({ short, landscape }) => ({
    kind: 'grid',
    margins: evenMargins(short * 0.05),
    grid: { rows: landscape ? 1 : 2, columns: landscape ? 2 : 1, gapX: short * 0.04, gapY: short * 0.04, linked: true },
    photo: { fill: false, rotate: true },
  }),
  four: ({ short }) => ({
    kind: 'grid',
    margins: evenMargins(short * 0.05),
    grid: { rows: 2, columns: 2, gapX: short * 0.04, gapY: short * 0.04, linked: true },
    photo: { fill: false, rotate: true },
  }),
  contact: (page) => contactSheet(page, 52, 3, 0.05, 0.025),
  dense: (page) => contactSheet(page, 30, 5, 0.04, 0.015),
  package: ({ short }) =>
    short >= 200
      ? packageOf(short, 0.03, [[130, 180], [90, 130], [90, 130]])
      : packageOf(short, 0.03, [[50, 75], [35, 45], [35, 45], [35, 45], [35, 45]]),
  passport: ({ short }) => packageOf(short, 0.05, Array.from({ length: 8 }, () => [35, 45])),
  free: freePage,
};
export const LAYOUT_IDS = Object.freeze(Object.keys(BUILT_INS));

/// Prints of `prints` packed on the pages of `settings`, as cells.
export function packCells(settings, prints) {
  const area = contentArea({ ...settings, kind: 'package' });
  return arrange(prints, area, settings.grid.gapX).map(normalizeCell);
}

/// `settings` with the layout `id` cut for its paper. What a layout does not
/// speak of stays: page, colour, identity plate, guides.
export function withLayout(settings, id) {
  const page = pageSize(settings);
  const cut = BUILT_INS[id]({ ...page, short: Math.min(page.width, page.height), landscape: page.width > page.height });
  const next = normalizeSettings({
    ...settings,
    layout: id,
    kind: cut.kind,
    margins: cut.margins,
    grid: { ...settings.grid, square: false, ...cut.grid },
    photo: { ...settings.photo, repeat: false, ...cut.photo },
    frame: Object.fromEntries(Object.entries(settings.frame).map(([part, value]) => [part, { ...value, ...NO_FRAME[part] }])),
    caption: { ...settings.caption, ...NO_CAPTION, ...cut.caption },
    cells: cut.cells ?? [],
  });
  if (!cut.sizes) return next;
  const prints = cut.sizes.map(([width, height], index) => ({ id: `cell-${index}`, width, height }));
  return { ...next, cells: packCells(next, prints) };
}

/// The paper changed under the layout: a built-in one is cut again for it.
export function withPaper(settings, paper) {
  const next = normalizeSettings({ ...settings, paper: { ...settings.paper, ...paper } });
  return BUILT_INS[next.layout] ? { ...withLayout(next, next.layout), frame: next.frame, caption: next.caption } : next;
}

/// The cells of every page and what is in them: `cellsOf(page)` gives
/// { id, box, item, index, crop, fill, turn }, `index` the place of the item in
/// `items` and the box where the photo and its frame go.
export function planSheets(settings, items, copies = 1) {
  if (settings.kind === 'free') {
    const byKey = new Map(items.map((item, index) => [item.key, index]));
    const count = settings.cells.reduce((last, cell) => Math.max(last, cell.page + 1), 1);
    return {
      count,
      cellsOf: (page) =>
        settings.cells
          .filter((cell) => cell.page === page)
          .map((cell) => {
            const index = byKey.get(cell.photo) ?? -1;
            return { id: cell.id, box: cell, item: items[index] ?? null, index, crop: cell.crop, fill: cell.fill, turn: cell.turn };
          }),
    };
  }
  const total = items.length * copies;
  const cellFor = (id, box, place) => {
    const index = Math.floor(place / copies);
    const item = place < total ? items[index] : null;
    return { id, box, item, index: item ? index : -1, crop: item?.crop, fill: item?.fill ?? null, turn: box.turn ?? 0 };
  };
  if (settings.kind === 'package') {
    const sides = settings.cells.reduce((last, cell) => Math.max(last, cell.page + 1), 1);
    return {
      count: Math.max(1, total) * sides,
      cellsOf: (page) =>
        settings.cells
          .filter((cell) => cell.page === page % sides)
          .map((cell) => cellFor(`${cell.id}/${page}`, cell, Math.floor(page / sides))),
    };
  }
  const { rows, columns, gapX, gapY } = settings.grid;
  const area = contentArea(settings);
  const slot = slotSize(settings);
  const size = cellSize(settings);
  const step = { x: slot.width + gapX, y: slot.height + captionBand(settings) + gapY };
  const perPage = settings.photo.repeat ? 1 : rows * columns;
  return {
    count: Math.max(1, Math.ceil(total / perPage)),
    cellsOf: (page) =>
      Array.from({ length: rows * columns }, (_, place) =>
        cellFor(
          `${page}/${place}`,
          {
            x: area.x + (place % columns) * step.x + (slot.width - size.width) / 2,
            y: area.y + Math.floor(place / columns) * step.y + (slot.height - size.height) / 2,
            ...size,
          },
          settings.photo.repeat ? page : page * perPage + place,
        ),
      ),
  };
}

const grown = (box, top, side = top, bottom = top) => ({
  x: box.x - side,
  y: box.y - top,
  width: box.width + 2 * side,
  height: box.height + top + bottom,
});

/// How a photo of `aspect` (width over height) stands in its cell: `clip` is
/// what shows of it, `image` where the whole photo would be, `turn` its quarter
/// turns counterclockwise; the parts of the frame grow outward from there.
export function placePhoto(settings, { box, crop, fill, turn }, aspect) {
  const { outline, border, mat } = settings.frame;
  const line = outline.on ? outline.width : 0;
  const edge = (border.on ? border.width : 0) + line;
  const around = (mat.on ? mat.width : 0) + edge;
  const below = around + (mat.on ? mat.bottom : 0);
  // A frame never takes more than two thirds of its cell.
  const scale = Math.min(1, (box.width * 0.66) / (2 * around || 1), (box.height * 0.66) / (around + below || 1));
  const inner = {
    x: box.x + around * scale,
    y: box.y + around * scale,
    width: box.width - 2 * around * scale,
    height: box.height - (around + below) * scale,
  };
  const upright = turn % 2 ? 1 / aspect : aspect;
  const better = settings.photo.rotate && (upright - 1) * (inner.width - inner.height) < 0;
  const turns = better ? (turn % 2 ? turn - 1 : turn + 1) : turn;
  const shape = turns % 2 ? 1 / aspect : aspect;
  const filled = fill ?? settings.photo.fill;
  let clip = inner;
  let image;
  if (filled) {
    const { zoom, x, y } = normalizeCrop(crop);
    const height = Math.max(inner.height, inner.width / shape) * zoom;
    const width = height * shape;
    image = { x: inner.x + (inner.width - width) * x, y: inner.y + (inner.height - height) * y, width, height };
  } else {
    const height = Math.min(inner.height, inner.width / shape);
    const width = height * shape;
    clip = { x: inner.x + (inner.width - width) / 2, y: inner.y + (inner.height - height) / 2, width, height };
    image = clip;
  }
  const edged = grown(clip, (border.on ? border.width : 0) * scale);
  const outlined = grown(edged, line * scale);
  const matted = mat.on ? grown(outlined, mat.width * scale, mat.width * scale, (mat.width + mat.bottom) * scale) : null;
  return {
    clip,
    image,
    turn: turns,
    filled,
    border: border.on ? edged : null,
    outline: outline.on ? outlined : null,
    mat: matted,
    matLine: matted && mat.line ? grown(outlined, Math.min(mat.width * 0.25, 3) * scale) : null,
    outer: matted ?? outlined,
  };
}

/// Black or white, whichever reads on `background`.
export function inkOn(background) {
  const [r, g, b] = [1, 3, 5].map((at) => parseInt(background.slice(at, at + 2), 16) / 255);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.45 ? '#000000' : '#ffffff';
}

const rect = (box, fill) => ({ t: 'rect', x: box.x, y: box.y, width: box.width, height: box.height, colour: fill });
const stroke = (box, width, ink) => [
  rect({ ...box, height: width }, ink),
  rect({ ...box, y: box.y + box.height - width, height: width }, ink),
  rect({ ...box, width }, ink),
  rect({ ...box, x: box.x + box.width - width, width }, ink),
];

// Where to cut, marked outside everything there is to cut: a mark never crosses
// a photo, and one cut of a guillotine follows a pair of them.
function cropMarks(outers, page, ink) {
  if (!outers.length) return [];
  const left = Math.min(...outers.map((box) => box.x));
  const top = Math.min(...outers.map((box) => box.y));
  const right = Math.max(...outers.map((box) => box.x + box.width));
  const bottom = Math.max(...outers.map((box) => box.y + box.height));
  const cuts = (first, size) => [...new Set(outers.flatMap((box) => [roundMm(box[first]), roundMm(box[first] + box[size])]))];
  const marks = [];
  const mark = (room, at) => {
    const length = Math.min(MARK_MM, room - MARK_GAP_MM);
    if (length > 0.5) marks.push(rect(at(length), ink));
  };
  const half = HAIRLINE_MM / 2;
  for (const x of cuts('x', 'width')) {
    mark(top, (height) => ({ x: x - half, y: top - MARK_GAP_MM - height, width: HAIRLINE_MM, height }));
    mark(page.height - bottom, (height) => ({ x: x - half, y: bottom + MARK_GAP_MM, width: HAIRLINE_MM, height }));
  }
  for (const y of cuts('y', 'height')) {
    mark(left, (width) => ({ x: left - MARK_GAP_MM - width, y: y - half, width, height: HAIRLINE_MM }));
    mark(page.width - right, (width) => ({ x: right + MARK_GAP_MM, y: y - half, width, height: HAIRLINE_MM }));
  }
  return marks;
}

function plateOps({ plate }, page, cells, about) {
  if (!plate.on) return [];
  const over = plate.each
    ? cells.filter((cell) => cell.item).map((cell) => cell.placed.clip)
    : [{ x: 0, y: 0, ...page }];
  return over.flatMap((area) => {
    const size = about.plate(plate.width * area.width);
    if (!size) return [];
    // The plate stays whole on the area at any turn.
    const [across, down] = plate.turn % 2 ? [size.height, size.width] : [size.width, size.height];
    const x = area.x + across / 2 + (area.width - across) * plate.x;
    const y = area.y + down / 2 + (area.height - down) * plate.y;
    const { kind, turn, opacity, colour: ink, text: words, image } = plate;
    return [{ t: 'plate', kind, x, y, ...size, turn, opacity, colour: ink, text: words, image }];
  });
}

/// One page as it is drawn, on screen and on paper: `ops` from the back to the
/// front, and each cell with the place of its photo. `about` answers for what
/// the sheet does not know: `aspect(item)`, `caption(item, index)` as lines,
/// `fit(text, width, size)`, `plate(width)` with the size of the plate, and
/// `info`, the job in a line.
export function composePage(settings, plan, number, about) {
  const page = pageSize(settings);
  const ink = inkOn(settings.page.background);
  const cells = plan.cellsOf(number).map((cell) => ({
    ...cell,
    placed: placePhoto(settings, cell, cell.item ? about.aspect(cell.item) : cell.box.width / cell.box.height),
  }));
  const ops = [rect({ x: 0, y: 0, ...page }, settings.page.background)];
  const plates = plateOps(settings, page, cells, about);
  const behind = settings.plate.behind && !settings.plate.each;
  if (behind) ops.push(...plates);
  const size = captionSize(settings);
  const lines = captionLines(settings);
  // One photo to a page keeps its caption close, a row of them keeps one line.
  const close = settings.kind === 'free' || settings.grid.rows * settings.grid.columns === 1;
  for (const { item, index, box, placed } of cells) {
    if (!item) continue;
    if (placed.mat) ops.push(rect(placed.mat, settings.frame.mat.colour));
    if (placed.matLine) ops.push(...stroke(placed.matLine, MAT_LINE_MM, settings.frame.mat.lineColour));
    if (placed.outline) ops.push(rect(placed.outline, settings.frame.outline.colour));
    if (placed.border) ops.push(rect(placed.border, settings.frame.border.colour));
    ops.push({ t: 'photo', key: item.key, clip: placed.clip, image: placed.image, turn: placed.turn });
    if (!lines) continue;
    const from = (close ? placed.outer.y + placed.outer.height : box.y + box.height) + TEXT_GAP_MM;
    about.caption(item, index).forEach((line, row) => {
      const fitted = about.fit(line, box.width, size);
      if (!fitted) return;
      const y = from + size * (0.95 + LINE_HEIGHT * row);
      ops.push({ t: 'text', x: box.x + box.width / 2, y, size, text: fitted, colour: ink });
    });
  }
  if (!behind) ops.push(...plates);
  const { margins } = settings;
  const middle = (margins.left + page.width - margins.right) / 2;
  const inner = page.width - margins.left - margins.right;
  const title = settings.page.title.trim();
  if (title) {
    ops.push({ t: 'text', x: middle, y: margins.top + TITLE_MM, size: TITLE_MM, text: about.fit(title, inner, TITLE_MM), colour: ink });
  }
  if (settings.page.numbers || settings.page.info) {
    const foot = [settings.page.info && about.info, settings.page.numbers && `${number + 1} / ${plan.count}`];
    const line = about.fit(foot.filter(Boolean).join('   '), inner, FOOT_MM);
    ops.push({ t: 'text', x: middle, y: page.height - margins.bottom - FOOT_MM * 0.2, size: FOOT_MM, text: line, colour: ink });
  }
  if (settings.page.marks) ops.push(...cropMarks(cells.filter((cell) => cell.item).map((cell) => cell.placed.outer), page, ink));
  return { ...page, number, ops, cells };
}
