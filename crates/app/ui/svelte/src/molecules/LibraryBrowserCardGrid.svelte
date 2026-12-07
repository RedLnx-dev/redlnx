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
  import { browserZoomClass } from '../lib/library/library-browser.svelte.js';

  let { children } = $props();
</script>

<div class="lib-browser-card-grid {browserZoomClass()}">
  {@render children?.()}
</div>

<style>
  .lib-browser-card-grid {
    display: grid;
    gap: var(--space-xs);
  }

  .lib-browser-card-grid > :global(.gallery-card) {
    aspect-ratio: 4 / 3;
  }

  .browser-zoom-0 {
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 4), 1fr));
  }

  .browser-zoom-1 {
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 5), 1fr));
  }

  .browser-zoom-2 {
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 6), 1fr));
  }

  .browser-zoom-3 {
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 8), 1fr));
  }

  .browser-zoom-4 {
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 10), 1fr));
  }
</style>
