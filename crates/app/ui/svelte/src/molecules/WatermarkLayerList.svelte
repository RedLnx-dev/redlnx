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
  import Button from '../atoms/Button.svelte';
  import WatermarkThumb from './WatermarkThumb.svelte';
  import { layerLabel } from '../lib/watermark.js';

  let {
    tr,
    layers = [],
    activeIndex = 0,
    hoverIndex = -1,
    thumbs = {},
    thumbKeyOf,
    onselect,
    onhover,
    onadd,
    onremove,
    onmove,
  } = $props();

  let stack = $state(null);
  let dragFrom = $state(null);
  let dropTarget = $state(null);

  function startDrag(index, event) {
    event.currentTarget.setPointerCapture?.(event.pointerId);
    dragFrom = index;
    dropTarget = index;
    onselect?.(index);
  }

  function moveDrag(event) {
    if (dragFrom === null || !stack) return;
    event.preventDefault();
    const rows = [...stack.children];
    const over = rows.findIndex((row) => {
      const bounds = row.getBoundingClientRect();
      return event.clientY >= bounds.top && event.clientY <= bounds.bottom;
    });
    if (over >= 0) dropTarget = over;
  }

  function finishDrag(event) {
    if (dragFrom === null) return;
    event.preventDefault();
    if (dropTarget !== null && dropTarget !== dragFrom) onmove?.(dragFrom, dropTarget);
    cancelDrag();
  }

  function cancelDrag() {
    dragFrom = null;
    dropTarget = null;
  }

  function reorderWithKeyboard(index, event) {
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    event.preventDefault();
    onmove?.(index, index + (event.key === 'ArrowUp' ? -1 : 1));
  }
</script>

<div class="layers">
  <ul bind:this={stack}>
    {#each layers as layer, index (index)}
      <li
        class:active={index === activeIndex}
        class:hot={index === hoverIndex}
        class:dragging={dragFrom === index}
        class:drop={dropTarget === index && dragFrom !== index}
      >
        <button
          type="button"
          class="grip"
          aria-label={tr('post.watermarkLayerReorder')}
          aria-keyshortcuts="ArrowUp ArrowDown"
          onclick={() => onselect?.(index)}
          onkeydown={(event) => reorderWithKeyboard(index, event)}
          onpointerdown={(event) => startDrag(index, event)}
          onpointermove={moveDrag}
          onpointerup={finishDrag}
          onpointercancel={cancelDrag}
        >
          <svg viewBox="0 0 12 16" stroke-width="1.6" aria-hidden="true">
            <path d="M3 3h.01M9 3h.01M3 8h.01M9 8h.01M3 13h.01M9 13h.01" />
          </svg>
        </button>
        <button
          type="button"
          class="pick"
          onclick={() => onselect?.(index)}
          onpointerenter={() => onhover?.(index)}
          onpointerleave={() => onhover?.(-1)}
          onfocus={() => onhover?.(index)}
          onblur={() => onhover?.(-1)}
        >
          <WatermarkThumb thumb={thumbs[thumbKeyOf?.(layer)]} size="sm" />
          <span class="copy">
            <span class="kind">{tr(`post.watermarkLayer_${layer.kind}`)}</span>
            <span class="art">{layerLabel(layer, tr)}</span>
          </span>
        </button>
        <button
          type="button"
          class="drop-layer"
          aria-label={tr('post.watermarkLayerRemove')}
          onclick={() => onremove?.(index)}
        >
          <svg viewBox="0 0 16 16" stroke-width="1.4" aria-hidden="true">
            <path d="M4 4l8 8m0-8-8 8" />
          </svg>
        </button>
      </li>
    {/each}
  </ul>
  <div class="add">
    <Button variant="secondary" size="sm" onclick={() => onadd?.('text')}>
      {tr('post.watermarkAddText')}
    </Button>
    <Button variant="secondary" size="sm" onclick={() => onadd?.('image')}>
      {tr('post.watermarkAddImageLayer')}
    </Button>
  </div>
</div>

<style>
  .layers {
    display: grid;
    gap: var(--space-2xs);
  }

  ul {
    display: grid;
    gap: var(--space-3xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-3xs);
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
  }

  li.active {
    border-color: var(--primary);
    background: var(--surface-hover);
  }

  li.hot:not(.active) {
    border-color: var(--border-light);
  }

  li.dragging {
    opacity: 0.5;
  }

  li.drop {
    border-color: var(--primary);
  }

  li.active .kind {
    color: var(--primary);
  }

  .pick {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    text-align: left;
    cursor: pointer;
  }

  .copy {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .kind {
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .art {
    overflow: hidden;
    color: var(--text);
    font-size: var(--fs-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .grip,
  .drop-layer {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 0;
    background: none;
    color: var(--text-muted);
    touch-action: none;
  }

  .grip {
    cursor: grab;
    user-select: none;
  }

  .grip:active {
    cursor: grabbing;
  }

  .drop-layer {
    cursor: pointer;
  }

  .grip:hover,
  .drop-layer:hover {
    color: var(--text-bright);
  }

  svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .add {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2xs);
  }
</style>
