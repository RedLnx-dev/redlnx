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
  import { THUMB_RATIO, markWindow } from '../lib/watermark-thumbs.js';

  let { thumb = null, size = 'md' } = $props();

  const crop = $derived(markWindow(thumb, THUMB_RATIO));
  const frame = $derived(
    crop
      ? [
          `--thumb-w:${(thumb.width / crop.width) * 100}%`,
          `--thumb-h:${(thumb.height / crop.height) * 100}%`,
          `--thumb-x:${(-crop.x / crop.width) * 100}%`,
          `--thumb-y:${(-crop.y / crop.height) * 100}%`,
        ].join(';')
      : '',
  );
</script>

<span class="thumb {size}">
  {#if crop}
    <img src={thumb.src} alt="" draggable="false" style={frame} />
  {/if}
</span>

<style>
  .thumb {
    position: relative;
    display: block;
    flex: none;
    overflow: hidden;
    aspect-ratio: 3 / 2;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
  }

  .sm {
    width: var(--space-xl);
  }

  .md {
    width: calc(var(--space-xl) * 1.5);
  }

  .lg {
    width: 100%;
  }

  img {
    position: absolute;
    left: var(--thumb-x);
    top: var(--thumb-y);
    width: var(--thumb-w);
    height: var(--thumb-h);
    user-select: none;
  }
</style>
