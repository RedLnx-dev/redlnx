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
  // The logopixel mark resolves every 9 s as an animated image (styles/loops.css,
  // made by tools/motion_loops): it repaints only on its own frames, which leaves
  // the GPU to the model the dialog waits on.
  let { children } = $props();
</script>

<div class="denoise-scene">
  <div class="art" aria-hidden="true"></div>
  {#if children}<div class="queue">{@render children()}</div>{/if}
</div>

<style>
  .denoise-scene {
    display: flex;
    align-items: center;
    width: 100%;
    height: calc(var(--space-xl) * 5);
    flex: none;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }
  .art {
    width: calc(var(--space-xl) * 4);
    height: calc(var(--space-xl) * 4);
    flex: none;
    margin: 0 calc(var(--space-xs) * 2);
    background-position: center;
    background-repeat: no-repeat;
    background-size: contain;
  }
  .queue { min-width: 0; flex: 1; padding-right: var(--space-sm); }
</style>
