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
  import { flip } from 'svelte/animate';
  import { scale } from 'svelte/transition';
  import { motionEasing, motionMs } from '../../motion-preference.js';

  const { viewerAssets, width, height, manager, thumbnail } = $props();

  // A month can unload with its tiles still drawn: they leave without a manager, and at once.
  const suspended = () => manager?.suspendTransitions ?? true;
  const reflow = (node, positions) =>
    flip(node, positions, { duration: suspended() ? 0 : motionMs('--dur-base'), easing: motionEasing('--ease-in-out') });
  const leave = (node) =>
    scale(node, {
      start: Number.parseFloat(getComputedStyle(node).getPropertyValue('--motion-scale-in')) || 1,
      duration: suspended() ? 0 : motionMs('--dur-out'),
      easing: motionEasing('--ease-out'),
    });
</script>

<div class="lib-grid-layer" style:height={height + 'px'} style:width={width + 'px'}>
  {#each viewerAssets as viewerAsset (viewerAsset.id)}
    {@const position = viewerAsset.position}
    {@const asset = viewerAsset.asset}
    <div
      class="lib-grid-cell"
      style:top={position.top + 'px'}
      style:inset-inline-start={position.left + 'px'}
      style:width={position.width + 'px'}
      style:height={position.height + 'px'}
      out:leave|global
      animate:reflow
    >
      {@render thumbnail({ asset, position })}
    </div>
  {/each}
</div>

<style>
  .lib-grid-layer {
    position: relative;
    overflow: clip;
    user-select: none;
  }

  .lib-grid-cell {
    position: absolute;
  }
</style>
