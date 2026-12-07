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
  import { guideFigure } from '../lib/crop-guides.js';

  let { guide = 'thirds', aspect = 1, stretch = false, frame = false } = $props();

  const figure = $derived(guideFigure(guide, aspect));
</script>

<svg
  class="crop-guide"
  viewBox="0 0 1 1"
  preserveAspectRatio={stretch ? 'none' : 'xMidYMid meet'}
  aria-hidden="true"
>
  {#if frame}
    <rect class="crop-guide-frame" x="0" y="0" width="1" height="1" vector-effect="non-scaling-stroke" />
  {/if}
  {#each figure.lines as line, index (index)}
    <line
      x1={line[0]}
      y1={line[1]}
      x2={line[2]}
      y2={line[3]}
      vector-effect="non-scaling-stroke"
    />
  {/each}
  {#each figure.paths as d, index (index)}
    <path {d} vector-effect="non-scaling-stroke" />
  {/each}
</svg>

<style>
  .crop-guide {
    display: block;
    width: 100%;
    height: 100%;
    overflow: visible;
    fill: none;
    stroke: currentColor;
    stroke-width: 1;
  }
  .crop-guide-frame {
    opacity: 0.45;
  }
</style>
