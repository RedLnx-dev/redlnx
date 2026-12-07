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
  import { tick } from 'svelte';

  let {
    side,
    layout,
    collapsed = false,
    empty = false,
    width,
    minWidth,
    defaultWidth,
    sectionsOpen = false,
    collapseLabel,
    resizeLabel,
    collapseAllLabel,
    getmax,
    ontogglecollapse,
    oncollapseall,
    onresizestart,
    oncommit,
    onsettle,
    children,
    header,
  } = $props();

  let dragging = $state(false);
  let startX = 0;
  let startWidth = 0;
  let draftWidth = 0;

  function variable() {
    return side === 'left' ? '--me-left-width' : '--me-right-width';
  }

  function clamp(value) {
    return Math.max(minWidth, Math.min(getmax?.() ?? value, value));
  }

  function apply(value) {
    draftWidth = Math.round(clamp(value));
    layout?.style.setProperty(variable(), `${draftWidth}px`);
  }

  function begin(event) {
    if (collapsed || !layout) return;
    dragging = true;
    startX = event.clientX;
    startWidth = Number.parseFloat(getComputedStyle(layout).getPropertyValue(variable())) || width;
    draftWidth = startWidth;
    event.currentTarget.setPointerCapture(event.pointerId);
    onresizestart?.();
    event.preventDefault();
  }

  function move(event) {
    if (!dragging) return;
    const delta = event.clientX - startX;
    apply(startWidth + (side === 'left' ? delta : -delta));
  }

  function end(event) {
    if (!dragging) return;
    dragging = false;
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    oncommit?.(draftWidth);
    onsettle?.();
  }

  function reset() {
    apply(defaultWidth);
    oncommit?.(draftWidth);
    onsettle?.();
  }

  // A key sets the width as the drag does: under the host's resize state and laid
  // out before it settles, so the column jumps instead of easing like a drawer.
  async function keyResize(event) {
    const direction = side === 'left' ? 1 : -1;
    const current = Number.parseFloat(layout?.style.getPropertyValue(variable())) || width;
    const next = {
      Home: defaultWidth,
      ArrowLeft: current - direction * 8,
      ArrowRight: current + direction * 8,
    }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    onresizestart?.();
    await tick();
    apply(next);
    oncommit?.(draftWidth);
    void layout?.offsetWidth;
    onsettle?.();
  }
</script>

{#snippet sectionControls()}
  {#if !collapsed}
    {#if oncollapseall}
      <button
        class="rail-control collapse-all-control"
        type="button"
        aria-label={collapseAllLabel}
        title={collapseAllLabel}
        aria-pressed={sectionsOpen}
        onclick={oncollapseall}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          {#if sectionsOpen}
            <path d="M4.5 3.4 8 6.6l3.5-3.2" />
            <path d="M4.5 12.6 8 9.4l3.5 3.2" />
          {:else}
            <path d="M4.5 6.6 8 3.4l3.5 3.2" />
            <path d="M4.5 9.4 8 12.6l3.5-3.2" />
          {/if}
        </svg>
      </button>
    {/if}
    <button
      class="rail-control collapse-control"
      type="button"
      aria-label={collapseLabel}
      title={collapseLabel}
      onclick={ontogglecollapse}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        {#if side === 'left'}
          <path d="M3.5 3v10" />
          <path d="M11 4.5 7.5 8 11 11.5" />
        {:else}
          <path d="M12.5 3v10" />
          <path d="M5 4.5 8.5 8 5 11.5" />
        {/if}
      </svg>
    </button>
  {/if}
{/snippet}

<div class="sidebar-rail {side}" class:collapsed class:empty class:has-header={Boolean(header)}>
  {#if header && !collapsed}
    <div class="rail-header">
      {@render header()}
      <div class="rail-header-controls">
        {@render sectionControls()}
      </div>
    </div>
  {/if}

  <aside class="rail-scroll manual-edit-sidebar" data-section-rail={side} inert={collapsed} aria-hidden={collapsed}>
    {@render children?.()}
  </aside>

  {#if !header && !collapsed}
    <div class="rail-controls">
      {@render sectionControls()}
    </div>
  {/if}

  {#if collapsed && !empty}
    <button
      class="collapse-handle"
      type="button"
      aria-label={collapseLabel}
      title={collapseLabel}
      onclick={ontogglecollapse}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        {#if side === 'left'}
          <path d="M6.5 4.2 10.3 8l-3.8 3.8" />
        {:else}
          <path d="M9.5 4.2 5.7 8l3.8 3.8" />
        {/if}
      </svg>
    </button>
  {/if}

  {#if !collapsed}
    <button
      class="resize-handle"
      class:is-dragging={dragging}
      type="button"
      aria-label={resizeLabel}
      onpointerdown={begin}
      onpointermove={move}
      onpointerup={end}
      onpointercancel={end}
      ondblclick={reset}
      onkeydown={keyResize}
    ></button>
  {/if}
</div>

<style>
  .sidebar-rail {
    --rail-control-size: calc(var(--space-lg) + var(--space-2xs));
    /* Two controls plus their gap and the inset the floating pair sits at. */
    --rail-control-clearance: calc(var(--rail-control-size) * 2 + var(--space-sm));
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    height: 100%;
    overflow: visible;
    background: var(--bg-elevated);
  }
  .sidebar-rail.collapsed {
    background: transparent;
  }
  .rail-header {
    display: flex;
    flex: none;
    align-items: stretch;
    border-bottom: 1px solid var(--border);
  }
  .rail-header-controls {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    opacity: 0;
    animation: rail-controls-in var(--dur-fast) var(--ease-out) calc(var(--dur-base) * 1.4) forwards;
  }
  .rail-scroll {
    flex: 1;
    width: 100%;
    min-height: 0;
    box-sizing: border-box;
    /* Explicit: with one axis set to auto the other computes to auto as well,
       and a panel a few pixels too wide then grows a horizontal scrollbar
       nothing in a rail ever needs. */
    overflow-x: hidden;
    overflow-y: auto;
    scrollbar-width: none;
  }
  .rail-scroll::-webkit-scrollbar {
    display: none;
  }
  .collapsed .rail-scroll {
    visibility: hidden;
    overflow: hidden;
  }
  /* oklab, not oklch: on a near-grey panel the engine drops the hue to `none`
     and paints the leftover chroma at hue 0, a red cast. */
  /* Every other section, whatever else sits between them in the rail. */
  .rail-scroll > :global(.sidebar-section) {
    --section-bg: var(--bg-elevated);
  }
  .rail-scroll > :global(:nth-child(even of .sidebar-section)) {
    --section-bg: oklab(from var(--bg-elevated) calc(l * 0.8) a b);
    background: var(--section-bg);
  }
  .rail-scroll > :global(:nth-child(even of .sidebar-section) > .manual-edit-panel-summary) {
    background: var(--section-bg);
  }
  /* On a light panel 80% lightness is a mid grey the muted text cannot read
     on: there the stripe is a light tint of the text instead. */
  :global(:root[data-scheme='light']) .rail-scroll > :global(:nth-child(even of .sidebar-section)) {
    --section-bg: color-mix(in srgb, var(--bg-elevated) 94%, var(--text));
    background: var(--section-bg);
  }
  :global(:root[data-scheme='light']) .rail-scroll > :global(:nth-child(even of .sidebar-section) > .manual-edit-panel-summary) {
    background: var(--section-bg);
  }
  .rail-controls {
    position: absolute;
    top: var(--space-xs);
    right: var(--space-xs);
    z-index: 2;
    display: flex;
    gap: var(--space-3xs);
    opacity: 0;
    animation: rail-controls-in var(--dur-fast) var(--ease-out) calc(var(--dur-base) * 1.4) forwards;
  }
  .rail-control {
    display: grid;
    place-items: center;
    width: var(--rail-control-size);
    height: var(--rail-control-size);
    padding: var(--space-3xs);
    border: 0;
    border-radius: var(--radius);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }
  .rail-control:hover,
  .rail-control.is-active {
    color: var(--text-bright);
    background: var(--bg-subtle);
  }
  .rail-control:focus-visible,
  .collapse-handle:focus-visible,
  .resize-handle:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .rail-control svg {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .collapse-handle {
    position: absolute;
    top: 50%;
    z-index: 4;
    display: grid;
    place-items: center;
    width: calc(var(--space-md) + var(--space-3xs));
    height: calc(var(--space-xl) * 1.5);
    padding: 0;
    color: var(--text-muted);
    background: color-mix(in srgb, var(--bg-elevated) 90%, transparent);
    border: 1px solid var(--border);
    transform: translateY(-50%);
    cursor: pointer;
    transition:
      width var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover),
      background var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
  }
  .left .collapse-handle {
    left: 0;
    border-left: 0;
    border-radius: 0 var(--radius) var(--radius) 0;
  }
  .right .collapse-handle {
    right: 0;
    border-right: 0;
    border-radius: var(--radius) 0 0 var(--radius);
  }
  .collapse-handle:active {
    transform: translateY(-50%);
  }
  .collapse-handle:hover,
  .collapse-handle:focus-visible {
    width: var(--space-lg);
    color: var(--text-bright);
    background: var(--bg-subtle);
    border-color: var(--border-strong);
  }
  .collapse-handle svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .resize-handle {
    position: absolute;
    top: 0;
    bottom: 0;
    z-index: 1;
    /* 3px a side wider than its old zone, still centred on the edge. */
    width: calc(var(--space-xs) + 6px);
    padding: 0;
    border: 0;
    background: transparent;
    touch-action: none;
    cursor: col-resize;
  }
  .left .resize-handle {
    right: calc(-0.5 * var(--space-xs) - 3px);
  }
  .right .resize-handle {
    left: calc(-0.5 * var(--space-xs) - 3px);
  }
  .resize-handle::after {
    content: '';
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
    color: transparent;
    transition: color var(--dur-fast) var(--ease-hover);
  }
  .resize-handle:hover::after,
  .resize-handle.is-dragging::after,
  .resize-handle:focus-visible::after {
    color: var(--primary);
  }
  .sidebar-rail :global(.rail-scroll > .sidebar-section:first-child > .manual-edit-panel-summary) {
    padding-right: var(--rail-control-clearance);
  }
  /* Without a header the rail controls float over the first section's header. */
  .sidebar-rail:not(.has-header) :global(.rail-scroll > .sidebar-section:first-child .section-tools) {
    right: var(--rail-control-clearance);
  }
  @keyframes rail-controls-in {
    to {
      opacity: 1;
    }
  }
</style>
