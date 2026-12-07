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

<script module>
  // One of the two loaders of the motion map, picked per session, played as its recording
  // (styles/loops.css, made by tools/motion_loops): an animated image that repaints only on its
  // own frames and holds no WebGL context, so loaders can come in crowds (a grid of cards, a tree
  // of folders) and leave the GPU to the work they wait on.
  const LOADERS = ['spinarc', 'spindots'];
  const loader = LOADERS[Math.floor(Math.random() * LOADERS.length)];
</script>

<script>
  let { size = '1.6rem', label = 'Loading' } = $props();
</script>

<span class="spinner" role="status" aria-label={label} style="--spinner-size:{size}">
  <span class="spinner-recording {loader}" aria-hidden="true"></span>
</span>

<style>
  .spinner {
    display: inline-block;
    position: relative;
    flex: none;
    width: 1em;
    height: 1em;
    font-size: var(--spinner-size);
    line-height: 1;
    vertical-align: middle;
  }

  .spinner-recording {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    background-position: center;
    background-repeat: no-repeat;
    background-size: contain;
  }
</style>
