<!--
  RedLnx - 2026 - Read the manifesto : https://redlnx.dev
  Agpl3 - © Daniele Di Egidio


                   ▄
                   █   ▄
                  █▀  ▄▀
                ▄██▒▄▄█
               ▄███▄▄███▄▄
     ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
       ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
         ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
            ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
           ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
           ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
          ████▀▀▒▒▒▒▒▀██▄
         ██▀▀       ▒▒▒███
        ▀▀              ▀▀█

     "The old world is dying, and the new world struggles to be born: now is the time of monsters."
     A. Gramsci

-->

<script>
  import { untrack } from 'svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import PrintPage from './PrintPage.svelte';
  import { t } from '../lib/library-bridge.js';
  import { beginPointerDrag } from '../lib/pointer-drag.js';
  import {
    changeCrop, changePlaces, changeSettings, desk, endGesture, movePhoto, photoName, setPrinted,
  } from '../lib/print/desk.svelte.js';
  import { carried, carryPhoto, snapLines, snapMove, stretch } from '../lib/print/handling.svelte.js';
  import { photoUrl, pixelsOf, wantFacts, wantPhoto } from '../lib/print/photos.svelte.js';
  import { composePage, contentArea, inkOn, slotSize, withGap, withMargin } from '../lib/print/sheet.js';
  import { formatSize, pixelsToDpi, toUnit, UNITS } from '../lib/print/units.js';

  // One page on the table: the sheet as it prints, and over it what the hand
  // takes hold of. `scale` is pixels to the millimetre.
  let { number, scale, about, plate, overlapping, dense = false, toneFilter = '', proofUrl = null, onphotomenu, onopen } = $props();

  const LOW_DPI = 200;
  const SNAP_PX = 7;
  const HANDLES = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];
  // Under this many pixels a cell has no room for its badges.
  const BADGE_PX = 56;

  let met = $state.raw({ x: null, y: null });

  const page = $derived(composePage(desk.settings, desk.plan, number, about));
  const placed = $derived(desk.settings.kind !== 'grid');
  const guides = $derived(dense ? {} : desk.settings.guides);
  const items = $derived(page.cells.map((cell) => cell.item).filter(Boolean));
  const area = $derived(contentArea(desk.settings));
  const ink = $derived(inkOn(desk.settings.page.background));
  const px = (mm) => `${mm * scale}px`;

  $effect(() => {
    const cells = page.cells;
    const ratio = scale * window.devicePixelRatio;
    let live = true;
    untrack(() => {
      for (const { item, placed: spot } of cells) {
        if (item) void wantPhoto(item, Math.max(spot.image.width, spot.image.height) * ratio, () => live);
      }
    });
    return () => (live = false);
  });
  $effect(() => {
    const { caption } = desk.settings;
    const shown = items;
    untrack(() => void wantFacts(shown, { caption }));
  });

  const byKey = $derived(new Map(items.map((item) => [item.key, item])));
  const picture = (key, mm) => {
    const px = mm * scale * window.devicePixelRatio;
    const raw = photoUrl(byKey.get(key), px);
    return (raw && proofUrl?.(raw, px)) || raw;
  };

  function dpiOf({ item, placed: spot }) {
    const pixels = item && pixelsOf(item);
    if (!pixels) return null;
    return Math.round(pixelsToDpi(Math.max(pixels.width, pixels.height), Math.max(spot.image.width, spot.image.height)));
  }

  const rulerSteps = $derived.by(() => {
    if (!guides.rulers) return null;
    const { unit } = desk.settings;
    const one = UNITS[unit].mm;
    // The smallest round step that leaves the numbers apart.
    const step = [1, 2, 5, 10, 20, 50, 100, 200].find((count) => count * one * scale >= 34) ?? 500;
    const ticks = (size) => Array.from({ length: Math.floor(size / one / step) + 1 }, (_, at) => ({ at: at * step * one, label: at * step }));
    const minor = (step * one) / (step % 5 ? 4 : 5);
    const between = (size) => Array.from({ length: Math.floor(size / minor) + 1 }, (_, at) => at * minor);
    return { across: ticks(page.width), down: ticks(page.height), minorX: between(page.width), minorY: between(page.height) };
  });

  // Where the hand moves a margin or the spacing: the line, and what it sets.
  const margins = $derived.by(() => {
    if (!guides.margins) return [];
    const { margins: edge } = desk.settings;
    return [
      { side: 'left', at: edge.left, across: true, value: (mm) => mm },
      { side: 'right', at: page.width - edge.right, across: true, value: (mm) => page.width - mm },
      { side: 'top', at: edge.top, across: false, value: (mm) => mm },
      { side: 'bottom', at: page.height - edge.bottom, across: false, value: (mm) => page.height - mm },
    ];
  });
  const gutters = $derived.by(() => {
    if (!guides.margins || placed) return [];
    const { rows, columns, gapX, gapY } = desk.settings.grid;
    const slot = slotSize(desk.settings);
    const down = (area.height - gapY * (rows - 1)) / rows;
    return [
      ...Array.from({ length: columns - 1 }, (_, at) => ({ axis: 'gapX', at, start: area.x + (at + 1) * slot.width + at * gapX, size: gapX, count: columns })),
      ...Array.from({ length: rows - 1 }, (_, at) => ({ axis: 'gapY', at, start: area.y + (at + 1) * down + at * gapY, size: gapY, count: rows })),
    ];
  });

  function dragMargin(event, line) {
    const from = line.across ? event.clientX : event.clientY;
    beginPointerDrag(event, {
      threshold: 1,
      onstart: () => {},
      onmove: (motion) => {
        const mm = line.at + ((line.across ? motion.clientX : motion.clientY) - from) / scale;
        changeSettings((settings) => withMargin(settings, line.side, line.value(mm)), `margin-${line.side}`);
      },
      onfinish: endGesture,
    });
  }

  function dragGutter(event, line) {
    const wide = line.axis === 'gapX';
    const from = wide ? event.clientX : event.clientY;
    beginPointerDrag(event, {
      threshold: 1,
      onstart: () => {},
      onmove: (motion) => {
        // The gutter opens from its middle, under the pointer on both sides.
        const moved = ((wide ? motion.clientX : motion.clientY) - from) / scale;
        changeSettings((settings) => withGap(settings, line.axis, line.size + moved * 2), line.axis);
      },
      onfinish: endGesture,
    });
  }

  function panCrop(event, cell) {
    const { image, clip } = cell.placed;
    const free = { x: clip.width - image.width, y: clip.height - image.height };
    const start = { x: event.clientX, y: event.clientY };
    const from = cell.crop;
    beginPointerDrag(event, {
      threshold: 2,
      onstart: () => {},
      onmove: (motion) => {
        const to = (axis, moved) =>
          Math.abs(free[axis]) < 0.01 ? from[axis] : Math.min(1, Math.max(0, from[axis] + moved / scale / free[axis]));
        const crop = { ...from, x: to('x', motion.clientX - start.x), y: to('y', motion.clientY - start.y) };
        changeCrop(cell, () => ({ crop }), `crop-${cell.id}`);
      },
      onfinish: endGesture,
    });
  }

  function movePlace(event, cell, handle = null) {
    const from = desk.settings.cells.find((place) => place.id === placeId(cell));
    const others = desk.settings.cells.filter((place) => place.page === from.page && place.id !== from.id);
    const lines = snapLines(page, desk.settings, others);
    const start = { x: event.clientX, y: event.clientY };
    beginPointerDrag(event, {
      threshold: 3,
      onstart: () => {},
      onmove: (motion) => {
        const dx = (motion.clientX - start.x) / scale;
        const dy = (motion.clientY - start.y) / scale;
        const reach = motion.altKey ? 0 : SNAP_PX / scale;
        const next = handle
          ? stretch(from, handle, dx, dy, lines, reach, from.locked !== motion.shiftKey)
          : snapMove({ ...from, x: from.x + dx, y: from.y + dy }, lines, reach);
        met = next.met;
        changePlaces((places) => places.map((place) => (place.id === from.id ? next.box : place)), `place-${from.id}`);
      },
      onfinish: () => {
        met = { x: null, y: null };
        endGesture();
      },
    });
  }

  // A cell of a package carries the page after the id of its place.
  const placeId = (cell) => cell.id.split('/')[0];

  function carry(event, cell) {
    carryPhoto(event, cell.item.key, (over) => dropOn(cell, over));
  }

  function dropOn(cell, over) {
    if (desk.settings.kind === 'free') {
      changePlaces((places) => {
        const target = places.find((place) => place.id === over);
        if (!target || target.id === cell.id) return places;
        return places.map((place) =>
          place.id === over ? { ...place, photo: cell.item.key } : place.id === cell.id ? { ...place, photo: target.photo ?? '' } : place,
        );
      });
      return;
    }
    const target = over && document.querySelector(`[data-print-cell="${CSS.escape(over)}"]`)?.dataset.printPhoto;
    if (target) movePhoto(cell.item.key, target);
  }

  function press(event, cell) {
    if (event.button !== 0) return;
    desk.cell = cell.id;
    if (dense) return;
    // Ctrl or Cmd reaches the photo inside a place that moves.
    if (placed && !(event.ctrlKey || event.metaKey)) movePlace(event, cell);
    else if (cell.item && cell.placed.filled) panCrop(event, cell);
    else if (cell.item && !placed) carry(event, cell);
  }

  function enlarge(event, cell) {
    // Ctrl and the wheel bring the sheet closer; Alt, the photo in its place.
    if (!event.altKey || !cell.placed.filled || desk.cell !== cell.id || !event.deltaY) return;
    event.preventDefault();
    event.stopPropagation();
    const zoom = Math.min(8, Math.max(1, cell.crop.zoom * (event.deltaY < 0 ? 1.06 : 1 / 1.06)));
    changeCrop(cell, ({ crop }) => ({ crop: { ...crop, zoom } }), `zoom-${cell.id}`);
  }

  const toggleFill = (cell) => cell.item && changeCrop(cell, () => ({ fill: !cell.placed.filled }));
</script>

<div class="sheet" class:dense style:width={px(page.width)} style:height={px(page.height)} style:--ink={ink}>
  <PrintPage {page} photo={picture} {plate} {toneFilter} label={t('workbench.page', { page: number + 1, pages: desk.plan.count })} />

  {#if rulerSteps}
    <svg class="ruler across" viewBox={`0 0 ${page.width * scale} 16`} aria-hidden="true">
      {#each rulerSteps.minorX as at (at)}<path d={`M${at * scale} 16v-3`} />{/each}
      {#each rulerSteps.across as { at, label } (label)}
        <path d={`M${at * scale} 16V8`} />
        <text x={at * scale + 3} y="9">{label}</text>
      {/each}
    </svg>
    <svg class="ruler down" viewBox={`0 0 16 ${page.height * scale}`} aria-hidden="true">
      {#each rulerSteps.minorY as at (at)}<path d={`M16 ${at * scale}h-3`} />{/each}
      {#each rulerSteps.down as { at, label } (label)}
        <path d={`M16 ${at * scale}H8`} />
        <text transform={`translate(9 ${at * scale - 3}) rotate(-90)`} text-anchor="start">{label}</text>
      {/each}
    </svg>
  {/if}

  {#each page.cells as cell (cell.id)}
    {@const selected = desk.cell === cell.id}
    {@const dpi = dpiOf(cell)}
    {@const wide = cell.box.width * scale}
    {@const roomy = Math.min(wide, cell.box.height * scale) > BADGE_PX}
    <div
      class="place"
      class:selected
      class:outlined={guides.cells}
      class:empty={!cell.item}
      class:target={carried.key && carried.over === cell.id}
      class:lifted={carried.key && carried.key === cell.item?.key}
      class:overlaps={placed && overlapping.has(placeId(cell))}
      style:left={px(cell.box.x)}
      style:top={px(cell.box.y)}
      style:width={px(cell.box.width)}
      style:height={px(cell.box.height)}
      data-print-cell={cell.id}
      data-print-photo={cell.item?.key}
    >
      <button
        type="button"
        class="hold"
        class:pans={cell.placed.filled && !placed}
        tabindex="-1"
        aria-pressed={selected}
        aria-label={cell.item ? photoName(cell.item.asset) : t('print.emptyPlace')}
        onpointerdown={(event) => press(event, cell)}
        onwheel={(event) => enlarge(event, cell)}
        ondblclick={() => (dense ? onopen(number) : toggleFill(cell))}
        oncontextmenu={(event) => {
          desk.cell = cell.id;
          onphotomenu(event, cell);
        }}
      ></button>
      {#if cell.item && roomy && !dense}
        {#if dpi && dpi < LOW_DPI}
          <span class="badge low">{t('print.dpi', { dpi })}</span>
        {/if}
        {#if guides.sizes && wide >= 88 && !(placed && selected)}
          <span class="badge size">{formatSize(cell.placed.clip.width, cell.placed.clip.height, desk.settings.unit)}</span>
        {/if}
        <span class="tools">
          {#if cell.placed.filled || placed}
            <button
              type="button"
              class="tool"
              tabindex="-1"
              aria-label={t('print.carry')}
              title={t('print.carry')}
              onpointerdown={(event) => {
                desk.cell = cell.id;
                carry(event, cell);
              }}
            ><MenuIcon name="transfer" size={13} /></button>
          {/if}
          <button
            type="button"
            class="tool"
            tabindex="-1"
            aria-label={t('print.remove')}
            title={t('print.remove')}
            onclick={() => setPrinted([cell.item.key], false)}
          ><MenuIcon name="reject" size={13} /></button>
        </span>
      {/if}
      {#if placed && selected && !dense}
        {#each HANDLES as handle (handle)}
          <span
            class="handle {handle}"
            role="presentation"
            onpointerdown={(event) => {
              event.stopPropagation();
              movePlace(event, cell, handle);
            }}
          ></span>
        {/each}
        <span class="badge measure">{formatSize(cell.box.width, cell.box.height, desk.settings.unit)}</span>
      {/if}
    </div>
  {/each}

  {#each gutters as line (line.axis + line.at)}
    <span
      class="gutter"
      class:across={line.axis === 'gapX'}
      role="presentation"
      title={`${t(`print.${line.axis}`)} ${toUnit(line.size, desk.settings.unit)} ${desk.settings.unit}`}
      style:left={px(line.axis === 'gapX' ? line.start : area.x)}
      style:top={px(line.axis === 'gapX' ? area.y : line.start)}
      style:width={px(line.axis === 'gapX' ? line.size : area.width)}
      style:height={px(line.axis === 'gapX' ? area.height : line.size)}
      onpointerdown={(event) => dragGutter(event, line)}
    ></span>
  {/each}
  {#each margins as line (line.side)}
    <span
      class="margin"
      class:across={line.across}
      role="presentation"
      title={`${t(`print.${line.side}`)} ${toUnit(desk.settings.margins[line.side], desk.settings.unit)} ${desk.settings.unit}`}
      style:left={line.across ? px(line.at) : null}
      style:top={line.across ? null : px(line.at)}
      onpointerdown={(event) => dragMargin(event, line)}
    ></span>
  {/each}
  {#if met.x !== null}<span class="snap across" style:left={px(met.x)}></span>{/if}
  {#if met.y !== null}<span class="snap" style:top={px(met.y)}></span>{/if}
</div>

<style>
  /* The sheet has its own left and right in every language. */
  .sheet {
    position: relative;
    direction: ltr;
    background: var(--viewer-bg-white);
    box-shadow: var(--brut-shadow);
    touch-action: none;
  }
  .place {
    position: absolute;
  }
  .place.outlined::after {
    position: absolute;
    inset: 0;
    border: 1px dashed color-mix(in srgb, var(--ink) 26%, transparent);
    pointer-events: none;
    content: '';
  }
  .place.empty.outlined::after {
    background: color-mix(in srgb, var(--ink) 5%, transparent);
  }
  .place:hover::after,
  .place.empty.target::after {
    border: 1px solid var(--primary-border);
  }
  .place.overlaps::after {
    position: absolute;
    inset: 0;
    border: 1px var(--warning-border-style) var(--warning);
    background: var(--warning-bg);
    pointer-events: none;
    content: '';
  }
  .place.selected::after,
  .place.target::after {
    position: absolute;
    inset: 0;
    border: 1px solid var(--primary);
    box-shadow: 0 0 0 1px var(--primary);
    pointer-events: none;
    content: '';
  }
  .place.target::after {
    background: var(--primary-bg);
  }
  .place.lifted {
    opacity: 0.35;
  }
  .hold {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    cursor: grab;
  }
  .hold.pans {
    cursor: move;
  }
  .place.empty .hold,
  .dense .hold {
    cursor: default;
  }
  .hold:active {
    cursor: grabbing;
  }
  .badge {
    position: absolute;
    z-index: 1;
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    pointer-events: none;
  }
  .badge.low {
    top: var(--space-2xs);
    left: var(--space-2xs);
    border: 1px var(--warning-border-style) var(--warning);
    color: var(--warning);
  }
  .badge.size {
    bottom: var(--space-2xs);
    left: 50%;
    max-width: calc(100% - var(--space-xs));
    overflow: hidden;
    text-overflow: ellipsis;
    transform: translateX(-50%);
  }
  .badge.measure {
    top: calc(100% + var(--space-2xs));
    left: 50%;
    background: var(--primary);
    color: var(--primary-contrast);
    transform: translateX(-50%);
  }
  .tools {
    position: absolute;
    top: var(--space-2xs);
    right: var(--space-2xs);
    z-index: 1;
    display: flex;
    gap: var(--space-3xs);
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-hover);
  }
  .place:hover .tools,
  .place.selected .tools {
    opacity: 1;
  }
  .tool {
    display: grid;
    width: var(--hit-min);
    height: var(--hit-min);
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    cursor: pointer;
  }
  .tool:hover {
    background: var(--primary);
    color: var(--primary-contrast);
  }
  .handle {
    position: absolute;
    z-index: 2;
    width: var(--space-xs);
    height: var(--space-xs);
    border: 1px solid var(--primary-contrast);
    background: var(--primary);
    transform: translate(-50%, -50%);
  }
  .nw { top: 0; left: 0; cursor: nwse-resize; }
  .n { top: 0; left: 50%; cursor: ns-resize; }
  .ne { top: 0; left: 100%; cursor: nesw-resize; }
  .e { top: 50%; left: 100%; cursor: ew-resize; }
  .se { top: 100%; left: 100%; cursor: nwse-resize; }
  .s { top: 100%; left: 50%; cursor: ns-resize; }
  .sw { top: 100%; left: 0; cursor: nesw-resize; }
  .w { top: 50%; left: 0; cursor: ew-resize; }
  .margin,
  .snap {
    position: absolute;
    left: 0;
    width: 100%;
    height: 0;
    border-top: 1px dashed color-mix(in srgb, var(--accent-blue) 70%, transparent);
  }
  .margin.across,
  .snap.across {
    top: 0;
    left: auto;
    width: 0;
    height: 100%;
    border-top: 0;
    border-left: 1px dashed color-mix(in srgb, var(--accent-blue) 70%, transparent);
  }
  .margin {
    cursor: ns-resize;
  }
  .margin.across {
    cursor: ew-resize;
  }
  /* Wide enough for the hand, the line in its middle. */
  .margin::before {
    position: absolute;
    inset: calc(var(--space-2xs) * -1) 0;
    content: '';
  }
  .margin.across::before {
    inset: 0 calc(var(--space-2xs) * -1);
  }
  .margin:hover {
    border-color: var(--primary);
  }
  .snap,
  .snap.across {
    z-index: 3;
    border-style: solid;
    border-color: var(--primary);
    pointer-events: none;
  }
  .gutter {
    position: absolute;
    min-height: 3px;
    cursor: ns-resize;
  }
  .gutter.across {
    min-width: 3px;
    cursor: ew-resize;
  }
  .gutter:hover {
    background: color-mix(in srgb, var(--accent-blue) 22%, transparent);
  }
  .ruler {
    position: absolute;
    overflow: visible;
    fill: none;
    stroke: var(--text-muted);
    stroke-width: 1;
    opacity: 0.7;
  }
  .ruler.across {
    bottom: 100%;
    left: 0;
    width: 100%;
    height: 16px;
    margin-bottom: var(--space-3xs);
  }
  .ruler.down {
    top: 0;
    right: 100%;
    width: 16px;
    height: 100%;
    margin-right: var(--space-3xs);
  }
  .ruler text {
    fill: var(--text-muted);
    stroke: none;
    font: 500 var(--fs-3xs) / 1 var(--mono);
  }
</style>
