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
  import { directionOf, PRINT_FONT } from '../lib/print/text.js';

  // One page of a print, drawn from its ops: the same on screen, in a thumbnail
  // and on paper, in millimetres. `photo(key, mm)` gives the picture of a photo
  // for the size its whole frame has, `plate(reference)` the one of a logo.
  // `toneFilter` previews print-only paper brightness/contrast compensation.
  let { page, photo, plate, label = '', toneFilter = '' } = $props();
</script>

<svg class="page" viewBox={`0 0 ${page.width} ${page.height}`} role="img" aria-label={label}>
  {#each page.ops as op, index (index)}
    {#if op.t === 'rect'}
      <rect x={op.x} y={op.y} width={op.width} height={op.height} fill={op.colour} />
    {:else if op.t === 'photo'}
      {@const url = photo(op.key, Math.max(op.image.width, op.image.height))}
      {@const upright = op.turn % 2 === 0}
      {@const width = upright ? op.image.width : op.image.height}
      {@const height = upright ? op.image.height : op.image.width}
      <!-- The outer svg cuts what stands out of the photo's place. -->
      <svg x={op.clip.x} y={op.clip.y} width={op.clip.width} height={op.clip.height} overflow="hidden">
        {#if url}
          <image
            href={url}
            x={-width / 2}
            y={-height / 2}
            {width}
            {height}
            preserveAspectRatio="xMidYMid slice"
            style:filter={toneFilter || null}
            transform={`translate(${op.image.x - op.clip.x + op.image.width / 2} ${op.image.y - op.clip.y + op.image.height / 2}) rotate(${-90 * op.turn})`}
          />
        {:else}
          <rect class="waiting" width="100%" height="100%" />
        {/if}
      </svg>
    {:else if op.t === 'text'}
      <text
        x={op.x}
        y={op.y}
        font-size={op.size}
        font-family={PRINT_FONT}
        direction={directionOf(op.text)}
        fill={op.colour}>{op.text}</text>
    {:else if op.kind === 'image'}
      {@const url = plate?.(op.image)}
      {#if url}
        <image
          href={url}
          x={-op.width / 2}
          y={-op.height / 2}
          width={op.width}
          height={op.height}
          opacity={op.opacity}
          transform={`translate(${op.x} ${op.y}) rotate(${-90 * op.turn})`}
        />
      {/if}
    {:else}
      <text
        y={(op.size ?? op.height * 0.72) * 0.35}
        font-size={op.size ?? op.height * 0.72}
        font-family={PRINT_FONT}
        direction={directionOf(op.text)}
        fill={op.colour}
        opacity={op.opacity}
        transform={`translate(${op.x} ${op.y}) rotate(${-90 * op.turn})`}>{op.text}</text>
    {/if}
  {/each}
</svg>

<style>
  .page {
    display: block;
    width: 100%;
    height: 100%;
  }
  .waiting {
    fill: var(--viewer-bg-silver);
  }
  text {
    font-weight: 600;
    font-kerning: none;
    text-anchor: middle;
    white-space: pre;
  }
</style>
