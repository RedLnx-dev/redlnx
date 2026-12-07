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
  let {
    value,
    min,
    max,
    defaultValue = min,
    step = 8,
    axis = 'x',
    // The grab edge is not always on the same side of what it resizes: a panel
    // docked right grows as the pointer moves left.
    invert = false,
    // A short bar in the middle instead of the hairline, for edges that already
    // have a rule of their own and would otherwise show two.
    grip = false,
    label,
    onstart,
    oninput,
    oncommit,
    // For a panel that closes from its own edge: the grip becomes a chevron
    // tab, and a press on it that does not travel (or Enter) calls this. The
    // double-click reset gives way to it; Home still resets.
    onpress,
  } = $props();

  const row = $derived(axis === 'y');
  const PRESS_SLOP = 3;
  // Half the length of the chevron tab along the edge, in px, with some slack.
  const PRESS_REACH = 24;

  let dragging = $state(false);
  let pressed = null;
  let startX = 0;
  let startWidth = 0;
  let draftWidth = 0;

  function clamp(width) {
    return Math.round(Math.max(min, Math.min(max, width)));
  }

  function apply(width) {
    draftWidth = clamp(width);
    oninput?.(draftWidth);
  }

  function begin(event) {
    if (event.button !== 0) return;
    dragging = true;
    const rect = event.currentTarget.getBoundingClientRect();
    const along = row ? event.clientX - (rect.left + rect.width / 2) : event.clientY - (rect.top + rect.height / 2);
    pressed = onpress && Math.abs(along) <= PRESS_REACH ? { x: event.clientX, y: event.clientY } : null;
    startX = row ? event.clientY : event.clientX;
    startWidth = clamp(value);
    draftWidth = startWidth;
    event.currentTarget.setPointerCapture(event.pointerId);
    onstart?.();
    event.preventDefault();
  }

  function move(event) {
    if (!dragging) return;
    const delta = row ? startX - event.clientY : event.clientX - startX;
    apply(startWidth + (invert ? -delta : delta));
  }

  function end(event) {
    if (!dragging) return;
    dragging = false;
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    oncommit?.(draftWidth);
    const still = pressed && Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y) < PRESS_SLOP;
    pressed = null;
    if (still && event.type === 'pointerup') onpress();
  }

  function reset() {
    apply(defaultValue);
    oncommit?.(draftWidth);
  }

  function keyResize(event) {
    const grow = row ? 'ArrowUp' : 'ArrowRight';
    const shrink = row ? 'ArrowDown' : 'ArrowLeft';
    if (event.key === 'Home') reset();
    else if (event.key === 'Enter' && onpress) onpress();
    else if (event.key === shrink) apply(value - step);
    else if (event.key === grow) apply(value + step);
    else return;
    if (event.key !== 'Home') oncommit?.(draftWidth);
    event.preventDefault();
  }
</script>

<button
  class="column-resize-handle"
  class:dragging
  class:row
  class:grip
  class:press={Boolean(onpress)}
  class:invert
  type="button"
  aria-label={label}
  onpointerdown={begin}
  onpointermove={move}
  onpointerup={end}
  onpointercancel={end}
  ondblclick={onpress ? undefined : reset}
  onkeydown={keyResize}
>
  {#if onpress}
    <svg class="press-chevron" viewBox="0 0 16 16" aria-hidden="true">
      <path d="m4 6 4 4 4-4" />
    </svg>
  {/if}
</button>

<style>
  /* The grab zone overhangs its grid track by 3px a side: wider than the hairline
     without taking the scrollbars and photos either side. Arrow keys move it too. */
  .column-resize-handle {
    position: relative;
    z-index: 9;
    align-self: stretch;
    width: calc(100% + 6px);
    margin-inline: -3px;
    min-height: 0;
    padding: 0;
    border: 0;
    background: transparent;
    touch-action: none;
    cursor: col-resize;
  }

  .column-resize-handle::after {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 50%;
    width: 1px;
    background: linear-gradient(
      to bottom,
      transparent 0%,
      currentColor 15%,
      currentColor 85%,
      transparent 100%
    );
    color: var(--border);
    content: '';
    transition: color var(--dur-fast) var(--ease-hover);
  }

  .column-resize-handle.row {
    align-self: auto;
    width: 100%;
    height: calc(var(--space-xs) + 6px);
    margin: -3px 0;
    cursor: row-resize;
  }

  .column-resize-handle.row::after {
    top: 50%;
    right: 0;
    bottom: auto;
    left: 0;
    width: auto;
    height: 1px;
    background: linear-gradient(
      to right,
      transparent 0%,
      currentColor 15%,
      currentColor 85%,
      transparent 100%
    );
  }

  /* Sits ON the hairline, not instead of it: the line says where the edge is,
     the bar says it can be dragged. */
  .column-resize-handle.grip::before {
    position: absolute;
    top: 50%;
    left: 50%;
    width: 1.25rem;
    height: 2px;
    border-radius: var(--radius-pill);
    background: currentColor;
    color: var(--border-light);
    transform: translate(-50%, -50%);
    transition: color var(--dur-fast) var(--ease-hover);
    content: '';
  }

  .column-resize-handle.grip:not(.row)::before {
    width: 2px;
    height: 1.25rem;
  }

  /* A grip that also closes its panel: a tab on the edge with a chevron
     pointing the way the panel goes. */
  /* The tab hangs from the hairline into the panel, flat where it meets the
     line: centred on it, the outer half would fall outside a panel that clips. */
  .column-resize-handle.press {
    --press-tab: 0.75rem;
  }
  .column-resize-handle.press::before {
    z-index: 1;
    width: 2.25rem;
    height: var(--press-tab);
    border: 1px solid currentColor;
    border-top: 0;
    border-radius: 0 0 var(--radius) var(--radius);
    background: var(--bg-elevated);
    transform: translate(-50%, 0);
    /* The tab is a button: the edge either side of it keeps the resize cursor. */
    cursor: pointer;
  }
  .column-resize-handle.press:not(.row)::before {
    width: var(--press-tab);
    height: 2.25rem;
    border: 1px solid currentColor;
    border-right: 0;
    border-radius: var(--radius) 0 0 var(--radius);
    transform: translate(-100%, -50%);
  }
  .column-resize-handle.press.invert:not(.row)::before {
    border: 1px solid currentColor;
    border-left: 0;
    border-radius: 0 var(--radius) var(--radius) 0;
    transform: translate(0, -50%);
  }
  .press-chevron {
    position: absolute;
    top: calc(50% + var(--press-tab) / 2);
    left: 50%;
    z-index: 2;
    width: 0.7rem;
    height: 0.7rem;
    fill: none;
    stroke: var(--text-muted);
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
    transform: translate(-50%, -50%);
    transition: stroke var(--dur-fast) var(--ease-hover);
    pointer-events: none;
  }
  .column-resize-handle:not(.row) .press-chevron {
    top: 50%;
    left: calc(50% - var(--press-tab) / 2);
    transform: translate(-50%, -50%) rotate(90deg);
  }
  .column-resize-handle.invert:not(.row) .press-chevron {
    left: calc(50% + var(--press-tab) / 2);
    transform: translate(-50%, -50%) rotate(-90deg);
  }
  .column-resize-handle:hover .press-chevron,
  .column-resize-handle.dragging .press-chevron,
  .column-resize-handle:focus-visible .press-chevron {
    stroke: var(--primary);
  }

  .column-resize-handle:hover::before,
  .column-resize-handle.dragging::before,
  .column-resize-handle:focus-visible::before {
    color: var(--primary);
  }

  .column-resize-handle:hover::after,
  .column-resize-handle.dragging::after,
  .column-resize-handle:focus-visible::after {
    color: var(--primary);
  }

  .column-resize-handle:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
</style>
