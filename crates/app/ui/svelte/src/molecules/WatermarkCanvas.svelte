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
    tr,
    src = '',
    width = 0,
    height = 0,
    placed = [],
    activeIndex = 0,
    hoverIndex = -1,
    ground = 'light',
    busy = false,
    onground,
    lead = null,
    onselect,
    onhover,
    ondrag,
  } = $props();

  const NUDGE = 1;
  const NUDGE_FAR = 5;

  let frame = $state(null);
  let drag = $state(null);

  function boxStyle(box) {
    const left = (box.x / (width || 1)) * 100;
    const top = (box.y / (height || 1)) * 100;
    return `left:${left}%;top:${top}%;width:${(box.width / (width || 1)) * 100}%;height:${(box.height / (height || 1)) * 100}%`;
  }

  function begin(event, box) {
    if (busy) return;
    onselect?.(box.index);
    frame?.setPointerCapture?.(event.pointerId);
    drag = { index: box.index, x: event.clientX, y: event.clientY };
  }

  function move(event) {
    if (!drag || !frame) return;
    const rect = frame.getBoundingClientRect();
    const rendered = Math.max(rect.width, rect.height);
    if (!rendered) return;
    const deltaX = ((event.clientX - drag.x) / rendered) * 100;
    const deltaY = ((event.clientY - drag.y) / rendered) * 100;
    const stepX = Math.trunc(deltaX);
    const stepY = Math.trunc(deltaY);
    if (!stepX && !stepY) return;
    drag = {
      ...drag,
      x: drag.x + (stepX / 100) * rendered,
      y: drag.y + (stepY / 100) * rendered,
    };
    ondrag?.(drag.index, stepX, stepY);
  }

  function end(event) {
    if (!drag) return;
    frame?.releasePointerCapture?.(event.pointerId);
    drag = null;
  }

  function nudge(index, event) {
    const step = event.shiftKey ? NUDGE_FAR : NUDGE;
    const by = {
      ArrowLeft: [-step, 0],
      ArrowRight: [step, 0],
      ArrowUp: [0, -step],
      ArrowDown: [0, step],
    }[event.key];
    if (!by) return;
    event.preventDefault();
    ondrag?.(index, by[0], by[1]);
  }
</script>

<div class="canvas">
  <div class="canvas-bar">
    {@render lead?.()}
    <span class="bar-label">{tr('post.watermarkGround')}</span>
    <div class="grounds" role="group" aria-label={tr('post.watermarkGround')}>
      <button
        type="button"
        aria-pressed={ground === 'light'}
        class:selected={ground === 'light'}
        onclick={() => onground?.('light')}
      >
        {tr('post.watermarkGroundLight')}
      </button>
      <button
        type="button"
        aria-pressed={ground === 'dark'}
        class:selected={ground === 'dark'}
        onclick={() => onground?.('dark')}
      >
        {tr('post.watermarkGroundDark')}
      </button>
    </div>
  </div>

  <div
    class="frame"
    class:busy
    class:dragging={!!drag}
    bind:this={frame}
    role="group"
    aria-label={tr('post.watermarkPreviewAlt')}
    style={`aspect-ratio:${width || 3} / ${height || 2}`}
    onpointermove={move}
    onpointerup={end}
    onpointercancel={end}
  >
    {#if src}
      <img {src} alt={tr('post.watermarkPreviewAlt')} draggable="false" />
    {/if}
    {#each placed as box (box.index)}
      <button
        type="button"
        class="handle"
        class:active={box.index === activeIndex}
        class:hot={box.index === hoverIndex}
        style={boxStyle(box)}
        aria-label={tr('post.watermarkDragLayer', { index: box.index + 1 })}
        aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown"
        onpointerdown={(event) => begin(event, box)}
        onkeydown={(event) => nudge(box.index, event)}
        onpointerenter={() => onhover?.(box.index)}
        onpointerleave={() => onhover?.(-1)}
        onfocus={() => onhover?.(box.index)}
        onblur={() => onhover?.(-1)}
      >
        <span class="grip north-west"></span>
        <span class="grip north-east"></span>
        <span class="grip south-west"></span>
        <span class="grip south-east"></span>
      </button>
    {/each}
  </div>
</div>

<style>
  .canvas {
    display: grid;
    gap: var(--space-2xs);
    min-width: 0;
  }

  .canvas-bar {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
  }

  .bar-label {
    margin-left: auto;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .grounds {
    display: flex;
    gap: var(--space-3xs);
  }

  .grounds button {
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    cursor: pointer;
  }

  .grounds button:hover {
    color: var(--text-bright);
    border-color: var(--border-light);
  }

  .grounds button.selected {
    border-color: var(--primary);
    color: var(--text-bright);
  }

  .frame {
    position: relative;
    display: grid;
    width: 100%;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
    touch-action: none;
  }

  .frame.busy img {
    opacity: 0.55;
  }

  .frame.dragging {
    border-color: var(--primary);
  }

  .frame img {
    width: 100%;
    height: 100%;
    object-fit: contain;
    user-select: none;
  }

  .handle {
    position: absolute;
    padding: 0;
    border: 1px dashed var(--text-muted);
    background: none;
    box-shadow:
      0 0 0 1px var(--surface-inset),
      inset 0 0 0 1px var(--surface-inset);
    cursor: grab;
  }

  .handle::before {
    content: "";
    position: absolute;
    inset: calc(var(--space-xs) * -1);
  }

  .handle.hot,
  .handle.active {
    border-style: solid;
    border-color: var(--primary);
    background: var(--surface-glint);
  }

  .handle:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  .handle:active,
  .dragging .handle.active {
    cursor: grabbing;
  }

  .grip {
    position: absolute;
    width: var(--space-2xs);
    height: var(--space-2xs);
    background: var(--primary);
    border-radius: var(--radius-sm);
    opacity: 0;
  }

  .handle.active .grip {
    opacity: 1;
  }

  .north-west {
    top: 0;
    left: 0;
    transform: translate(-50%, -50%);
  }

  .north-east {
    top: 0;
    right: 0;
    transform: translate(50%, -50%);
  }

  .south-west {
    bottom: 0;
    left: 0;
    transform: translate(-50%, 50%);
  }

  .south-east {
    bottom: 0;
    right: 0;
    transform: translate(50%, 50%);
  }
</style>
