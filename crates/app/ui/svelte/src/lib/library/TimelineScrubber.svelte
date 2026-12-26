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
  // Portions adapted from immich-app/immich (AGPL-3.0)
  import { timelineRailLabels } from './browser-context.js';
  import { getLanguage, t } from '../library-bridge.js';
  import { keyboardCaptured, registerShortcutHandler } from '../shortcut-bridge.js';
  import { libraryTimeline, requestTimelineJump } from './library-timeline.svelte.js';

  // The library grid's rail by default; another list passes its own months and jump.
  let { timeline = libraryTimeline, onjump = requestTimelineJump, controls = 'library-grid-svelte-root' } = $props();

  const PADDING_TOP = 28;
  const PADDING_BOTTOM = 10;
  const MIN_YEAR_LABEL_DISTANCE = 16;
  const MIN_TICK_DISTANCE = 3;
  // Inside an opened year every month keeps at least a label's height; the
  // year takes this share of the rail and the other years squeeze into the rest.
  const MIN_MONTH_HEIGHT = MIN_YEAR_LABEL_DISTANCE;
  const OPEN_YEAR_SHARE = 0.7;
  // Outlasts the zoom transition, so geometry updates outside it stay instant.
  const ZOOM_SETTLE_MS = 450;
  const DRAG_SLOP = 3;

  let element = $state(null);
  let height = $state(0);
  let hovering = $state(false);
  let dragging = $state(false);
  let hoverY = $state(PADDING_TOP);
  let zoomYear = $state(null);
  let zooming = $state(false);
  let overCommand = $state(false);
  let pressY = 0;
  let pressBand = null;
  let pressZoomed = null;
  let dragMoved = false;
  let settleTimer = null;

  const usable = $derived(Math.max(1, height - PADDING_TOP - PADDING_BOTTOM));
  const scale = $derived(
    timeline.totalHeight > 0 ? usable / timeline.totalHeight : 0,
  );

  function labelOf(ym) {
    return ym === 'unknown' ? t('catalog.scrubberNoDate') : ym;
  }

  function monthLabel(ym) {
    const date = new Date(Number(ym.slice(0, 4)), Number(ym.slice(5, 7)) - 1, 1);
    return date.toLocaleDateString(getLanguage() || undefined, { month: 'short' });
  }

  // Segments are positioned by their top edge, where their month starts, so the
  // spacing between two labels is exactly the run between them and never overlaps.
  // Each keeps its run in the grid (`top`, `run`) so the rail maps both ways.
  const fullSegments = $derived.by(() => {
    const out = [];
    let y = 0;
    let lastLabelY = -Infinity;
    let lastTickY = -Infinity;
    let previousYear = null;
    const labels = timelineRailLabels(timeline.months);
    for (const [index, month] of timeline.months.entries()) {
      const year = labels[index];
      const band = month.ym === 'unknown' ? 'unknown' : month.ym.slice(0, 4);
      const top = index ? month.top : 0;
      const run = Math.max(0, (timeline.months[index + 1]?.top ?? timeline.totalHeight) - top);
      const height = run * scale;
      const yearStart = !out.length || out.at(-1).band !== band;
      const segment = {
        ym: month.ym,
        label: labelOf(month.ym),
        band,
        top,
        run,
        jumpTop: month.top,
        y,
        labelY: y,
        height,
        yearStart,
        hasLabel: false,
        hasTick: false,
        text: year,
        yearLabel: false,
      };
      if (year && year !== previousYear && y - lastLabelY >= MIN_YEAR_LABEL_DISTANCE) {
        segment.hasLabel = true;
        segment.yearLabel = year === band;
        lastLabelY = y;
        previousYear = year;
      }
      if (yearStart || y - lastTickY >= MIN_TICK_DISTANCE) {
        segment.hasTick = true;
        lastTickY = y;
      }
      y += height;
      out.push(segment);
    }
    return out;
  });

  // Any dated year opens while the rail shows years, labelled or squeezed out.
  const yearRail = $derived(fullSegments.some((segment) => segment.yearLabel));

  function opensYear(band) {
    return Boolean(band) && band !== 'unknown' && yearRail && fullSegments.some((segment) => segment.band === band);
  }

  const zoomed = $derived(opensYear(zoomYear) ? zoomYear : null);

  // The open year takes most of the rail (months proportional, at least a
  // label tall); other years share the rest, labelled nearest first where a
  // label fits.
  const segments = $derived.by(() => {
    if (!zoomed) return fullSegments;
    const first = fullSegments.findIndex((segment) => segment.band === zoomed);
    let last = first;
    while (fullSegments[last + 1]?.band === zoomed) last += 1;
    const inside = fullSegments.slice(first, last + 1);
    const months = [];
    for (const segment of inside) {
      const ym = segment.ym.slice(0, 7);
      if (months.at(-1)?.ym === ym) months.at(-1).segments.push(segment);
      else months.push({ ym, segments: [segment] });
    }
    const runOf = (list) => list.reduce((sum, segment) => sum + segment.run, 0);
    const yearRun = runOf(inside);
    const outsideRun = runOf(fullSegments) - yearRun;
    const span = outsideRun > 0 ? usable * OPEN_YEAR_SHARE : usable;
    const squeeze = outsideRun > 0 ? (usable - span) / outsideRun : 0;
    const minimum = Math.min(MIN_MONTH_HEIGHT, span / months.length);
    const spare = span - minimum * months.length;
    const out = [];
    let y = 0;
    let lastLabelY = -Infinity;
    let lastTickY = -Infinity;
    const squeezed = (segment) => {
      const height = segment.run * squeeze;
      const hasTick = segment.yearStart || y - lastTickY >= MIN_TICK_DISTANCE;
      if (hasTick) lastTickY = y;
      out.push({ ...segment, y, labelY: y, height, hasLabel: false, hasTick, yearLabel: false });
      y += height;
    };
    fullSegments.slice(0, first).forEach(squeezed);
    for (const month of months) {
      const monthRun = month.segments.reduce((sum, segment) => sum + segment.run, 0);
      const monthHeight = minimum + (yearRun > 0 ? (spare * monthRun) / yearRun : spare / months.length);
      for (const [index, segment] of month.segments.entries()) {
        const height = monthRun > 0 ? (monthHeight * segment.run) / monthRun : monthHeight / month.segments.length;
        const monthStart = index === 0;
        const hasLabel = monthStart && y - lastLabelY >= MIN_YEAR_LABEL_DISTANCE;
        const hasTick = monthStart || y - lastTickY >= MIN_TICK_DISTANCE;
        if (hasLabel) lastLabelY = y;
        if (hasTick) lastTickY = y;
        out.push({
          ...segment,
          y,
          labelY: y,
          height,
          yearStart: monthStart,
          hasLabel,
          hasTick,
          text: hasLabel ? monthLabel(segment.ym) : '',
          yearLabel: false,
        });
        y += height;
      }
    }
    fullSegments.slice(last + 1).forEach(squeezed);
    // A neighbour too thin for its label leans it away from the opened year.
    const taken = out.filter((segment) => segment.hasLabel).map((segment) => segment.labelY);
    const firstMonthY = Math.min(...taken);
    const lastMonthY = Math.max(...taken);
    const years = out
      .map((segment, index) => ({ segment, index }))
      .filter(({ segment, index }) => (index < first || index > last) && segment.yearStart && opensYear(segment.band))
      .sort((a, b) => Math.abs(a.segment.band - zoomed) - Math.abs(b.segment.band - zoomed));
    for (const { segment, index } of years) {
      const edge = index < first
        ? Math.min(segment.y, firstMonthY - MIN_YEAR_LABEL_DISTANCE)
        : Math.max(segment.y, lastMonthY + MIN_YEAR_LABEL_DISTANCE);
      const labelY = Math.min(Math.max(edge, MIN_YEAR_LABEL_DISTANCE / 2), usable - MIN_YEAR_LABEL_DISTANCE / 2);
      if (taken.some((other) => Math.abs(other - labelY) < MIN_YEAR_LABEL_DISTANCE)) continue;
      taken.push(labelY);
      out[index] = { ...segment, hasLabel: true, yearLabel: true, text: segment.band, labelY };
    }
    return out;
  });

  // One band per year: how far each year stretches along the rail.
  const bands = $derived.by(() => {
    const out = [];
    for (const segment of segments) {
      const last = out.at(-1);
      if (last && last.band === segment.band) last.height += segment.height;
      else out.push({ band: segment.band, y: segment.y, height: segment.height });
    }
    return out;
  });

  function railToGrid(railY) {
    if (!segments.length) return scale > 0 ? railY / scale : 0;
    const segment = segments.find((item) => railY < item.y + item.height) ?? segments.at(-1);
    const fraction = segment.height > 0 ? Math.min(1, Math.max(0, (railY - segment.y) / segment.height)) : 0;
    return segment.top + fraction * segment.run;
  }

  function gridToRail(gridTop) {
    if (!segments.length) return gridTop * scale;
    const segment = segments.findLast((item) => item.top <= gridTop) ?? segments[0];
    const fraction = segment.run > 0 ? Math.min(1, Math.max(0, (gridTop - segment.top) / segment.run)) : 0;
    return segment.y + fraction * segment.height;
  }

  const indicatorY = $derived(
    PADDING_TOP + Math.min(Math.max(gridToRail(timeline.scrollTop), 0), usable),
  );

  // A list with no dates to mark (search results) still has a length: the rail
  // then shows how much of it the window holds, as the stretch you are on.
  const plain = $derived(!segments.length && timeline.totalHeight > 0);
  const windowHeight = $derived(
    Math.min(usable, Math.max(MIN_YEAR_LABEL_DISTANCE, timeline.viewportHeight * scale)),
  );

  function segmentAt(y) {
    const railY = y - PADDING_TOP;
    return segments.find((segment) => railY < segment.y + segment.height) ?? segments.at(-1) ?? null;
  }

  const hoverLabel = $derived(segmentAt(hoverY)?.label ?? '');
  const currentBand = $derived(segmentAt(indicatorY)?.band ?? null);

  function clampY(clientY) {
    const rect = element.getBoundingClientRect();
    const y = clientY - rect.top;
    return Math.min(Math.max(y, PADDING_TOP), PADDING_TOP + usable);
  }

  function trackHover(clientY) {
    if (!element) return;
    hoverY = clampY(clientY);
  }

  function maxTop() {
    return Math.max(0, timeline.totalHeight - timeline.viewportHeight);
  }

  function scrub(clientY) {
    if (!element || scale <= 0) return;
    hoverY = clampY(clientY);
    onjump(Math.min(railToGrid(hoverY - PADDING_TOP), maxTop()));
  }

  function currentSegmentIndex() {
    return Math.max(0, segments.indexOf(segmentAt(indicatorY)));
  }

  function jumpToSegment(index) {
    const segment = segments[index];
    if (!segment) return;
    onjump(Math.min(segment.jumpTop, maxTop()));
  }

  function settle() {
    zooming = true;
    clearTimeout(settleTimer);
    settleTimer = setTimeout(() => (zooming = false), ZOOM_SETTLE_MS);
  }

  function openYear(year, jump = true) {
    if (!year || year === zoomed) return;
    settle();
    zoomYear = year;
    const start = fullSegments.find((segment) => segment.band === year);
    if (jump && start) onjump(Math.min(start.jumpTop, maxTop()));
  }

  // A double click opens the year under its first press, which already moved
  // the grid there; on the open year it closes it.
  function toggleYear() {
    if (pressBand && pressBand === pressZoomed) closeYear();
    else if (opensYear(pressBand)) openYear(pressBand, false);
  }

  function closeYear() {
    if (!zoomed) return;
    settle();
    zoomYear = null;
    overCommand = false;
  }

  $effect(() => {
    const off = registerShortcutHandler('global.dismiss', {
      when: () => Boolean(zoomed && element?.offsetParent && !keyboardCaptured(element)),
      run: () => closeYear(),
    });
    return () => {
      off();
      clearTimeout(settleTimer);
    };
  });

  function onKeydown(event) {
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      jumpToSegment(Math.max(0, currentSegmentIndex() - 1));
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      jumpToSegment(Math.min(segments.length - 1, currentSegmentIndex() + 1));
    } else if (event.key === 'Enter' && !zoomed) {
      const band = segmentAt(indicatorY)?.band;
      if (!opensYear(band)) return;
      event.preventDefault();
      openYear(band);
    }
  }
</script>

<svelte:window
  onmousemove={(event) => {
    if (!dragging) return;
    // A press that has not moved stays on what it hit: the months landing under
    // it change the rail, and the same height would mean another one.
    dragMoved ||= Math.abs(event.clientY - pressY) > DRAG_SLOP;
    if (dragMoved) scrub(event.clientY);
  }}
  onmouseup={() => (dragging = false)}
/>

<div
  class="scrubber"
  class:zooming
  role="scrollbar"
  tabindex="0"
  aria-controls={controls}
  aria-valuetext={hoverLabel}
  aria-valuenow={Math.round(indicatorY)}
  aria-valuemin={PADDING_TOP}
  aria-valuemax={PADDING_TOP + usable}
  bind:this={element}
  bind:clientHeight={height}
  onmouseenter={() => (hovering = true)}
  onmouseleave={() => (hovering = false)}
  onmousemove={(event) => !dragging && trackHover(event.clientY)}
  onmousedown={(event) => {
    if (event.detail === 1) {
      pressBand = event.target.closest('[data-band]')?.dataset.band ?? segmentAt(clampY(event.clientY))?.band ?? null;
      pressZoomed = zoomed;
    }
    dragging = true;
    dragMoved = false;
    pressY = event.clientY;
    scrub(event.clientY);
  }}
  ondblclick={toggleYear}
  onkeydown={onKeydown}
  draggable="false"
>
  {#if zoomed}
    <button
      type="button"
      class="scrubber-zoom"
      aria-label={t('catalog.scrubberAllYears')}
      onmousedown={(event) => event.stopPropagation()}
      onmouseenter={() => (overCommand = true)}
      onmouseleave={() => (overCommand = false)}
      onclick={closeYear}
    >
      <span>{zoomed}</span>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="M3 3l10 10M13 3L3 13" fill="none" stroke="currentColor" stroke-width="1.8" />
      </svg>
    </button>
  {/if}
  {#if (hovering || dragging) && hoverLabel && !overCommand}
    <span class="scrubber-hover" style:top={`${hoverY}px`}>{hoverLabel}</span>
  {/if}
  <span class="scrubber-indicator" style:top={`${indicatorY}px`}></span>
  <div class="scrubber-track" style:top={`${PADDING_TOP}px`}>
    {#if plain}
      <div class="scrubber-band" style:top="0px" style:height={`${usable}px`}></div>
      <div
        class="scrubber-band current"
        style:top={`${Math.min(indicatorY - PADDING_TOP, usable - windowHeight)}px`}
        style:height={`${windowHeight}px`}
      ></div>
    {/if}
    {#each bands as band, index (band.band)}
      <div
        class="scrubber-band"
        class:alt={index % 2 === 1}
        class:current={band.band === currentBand}
        style:top={`${band.y}px`}
        style:height={`${band.height}px`}
      ></div>
    {/each}
    {#each segments as segment (segment.ym)}
      {#if segment.hasTick}
        <span class="scrubber-tick" class:year-start={segment.yearStart} style:transform={`translateY(${segment.y}px)`}></span>
      {/if}
      {#if segment.hasLabel && segment.yearLabel}
        <button
          type="button"
          class="scrubber-year is-year"
          class:current={segment.band === currentBand}
          style:transform={`translateY(calc(${segment.labelY}px - 50%))`}
          data-band={segment.band}
          tabindex="-1"
          onclick={() => !dragMoved && openYear(segment.band)}
        >{segment.text}</button>
      {:else if segment.hasLabel}
        <span
          class="scrubber-year"
          class:is-month={zoomed === segment.band}
          class:current={segment.band === currentBand}
          style:transform={`translateY(calc(${segment.labelY}px - 50%))`}
        >{segment.text}</span>
      {/if}
    {/each}
  </div>
</div>

<style>
  .scrubber {
    --scrubber-zoom-dur: var(--dur-drawer);

    position: relative;
    width: 100%;
    height: 100%;
    overflow: hidden;
    user-select: none;
    cursor: row-resize;
  }

  .scrubber:focus-visible {
    outline: none;
    background-image: linear-gradient(90deg, var(--primary-border) 0%, color-mix(in srgb, var(--primary-border) 30%, transparent) 55%, transparent 100%);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  /* The opened year names itself where the rail starts; a click or Esc lets go. */
  .scrubber-zoom {
    position: absolute;
    z-index: 2;
    top: var(--space-3xs);
    right: var(--space-3xs);
    left: var(--space-3xs);
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--primary);
    border-radius: var(--radius-sm);
    background: var(--primary-bg);
    color: var(--primary);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: normal;
    cursor: pointer;
    animation: scrubber-zoom-in var(--dur-popover) var(--ease-out);
    transition:
      background-color var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover);
  }

  .scrubber-zoom svg {
    flex: none;
    width: var(--space-xs);
    height: var(--space-xs);
  }

  /* The open year wears the accent, like the section it stands in; pointing at
     it fills it, the click that lets the year go. */
  .scrubber-zoom:hover,
  .scrubber-zoom:focus-visible {
    outline: none;
    background: var(--primary);
    color: var(--primary-contrast);
  }

  @keyframes scrubber-zoom-in {
    from {
      opacity: 0;
      transform: translateY(calc(var(--motion-shift) * -1)) scale(var(--motion-scale-in));
    }
  }

  .scrubber-hover {
    position: absolute;
    right: 0;
    z-index: 1;
    transform: translateY(-100%);
    padding: var(--space-3xs) var(--space-2xs);
    border-bottom: 1px solid var(--primary);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    color: var(--text);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    white-space: nowrap;
    pointer-events: none;
  }

  .scrubber-indicator {
    position: absolute;
    z-index: 1;
    right: 0;
    left: var(--space-2xs);
    height: 2px;
    background: linear-gradient(90deg, transparent, var(--primary) 45%, var(--primary) 85%, transparent);
    pointer-events: none;
  }

  .scrubber-track {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  /* Year bands: alternate years carry a whisper of fill fading in toward the
     rail, the year you are in warms to the accent, and a guide on the rail
     shows how far each year runs. */
  .scrubber-band {
    position: absolute;
    right: 0;
    left: var(--space-2xs);
    transition: background-color var(--dur-fade) var(--ease-hover);
  }

  .scrubber-band.alt {
    background: linear-gradient(90deg, transparent, color-mix(in srgb, var(--text-bright) 3%, transparent));
  }

  /* The warm band dissolves at both ends instead of stopping on a line. */
  .scrubber-band.current {
    background: linear-gradient(90deg, transparent, color-mix(in srgb, var(--primary) 9%, transparent));
    mask-image: linear-gradient(
      to bottom,
      transparent,
      var(--primary) var(--space-lg),
      var(--primary) calc(100% - var(--space-lg)),
      transparent
    );
  }

  .scrubber-band::after {
    content: "";
    position: absolute;
    top: 2px;
    right: var(--space-xs);
    bottom: 2px;
    width: 1px;
    background: linear-gradient(to bottom, var(--border-light), color-mix(in srgb, var(--border-light) 35%, transparent));
  }

  .scrubber-band.current::after {
    background: linear-gradient(to bottom, var(--primary), color-mix(in srgb, var(--primary) 25%, transparent));
  }

  .scrubber-tick {
    position: absolute;
    top: 0;
    right: var(--space-xs);
    width: var(--space-3xs);
    height: 1px;
    background: var(--border-light);
  }

  .scrubber-tick.year-start {
    width: var(--space-xs);
    background: var(--text-muted);
  }

  .scrubber-year {
    position: absolute;
    top: 0;
    right: calc(var(--space-xs) + var(--space-sm));
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    transition: color var(--dur-fade) var(--ease-hover);
  }

  /* A year label opens its year; it stays out of the tab order, where Enter on
     the focused rail opens the current year instead. */
  .scrubber-year.is-year {
    padding: 0;
    border: 0;
    background: none;
    letter-spacing: normal;
    cursor: pointer;
    pointer-events: auto;
  }

  .scrubber-year.is-year:hover {
    color: var(--primary);
  }

  .scrubber-year.is-month {
    text-transform: uppercase;
  }

  .scrubber-year.current {
    color: var(--text-bright);
  }

  /* Opening or closing a year: the rail stretches the chosen year over its
     whole height while its neighbours slide out past the edges. Only during
     the gesture, so live geometry updates keep moving the rail instantly. */
  .scrubber.zooming .scrubber-band {
    transition:
      top var(--scrubber-zoom-dur) var(--ease-in-out),
      height var(--scrubber-zoom-dur) var(--ease-in-out),
      background-color var(--dur-fade) var(--ease-hover);
  }

  .scrubber.zooming .scrubber-tick,
  .scrubber.zooming .scrubber-year {
    transition:
      transform var(--scrubber-zoom-dur) var(--ease-in-out),
      color var(--dur-fade) var(--ease-hover);
  }

  .scrubber.zooming .scrubber-indicator {
    transition: top var(--scrubber-zoom-dur) var(--ease-in-out);
  }

  .scrubber.zooming .scrubber-year.is-month {
    animation: scrubber-month-in var(--dur-fade) var(--ease-out);
  }

  @keyframes scrubber-month-in {
    from {
      opacity: 0;
    }
  }
</style>
