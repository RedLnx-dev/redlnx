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
  let { height = 'clamp(5rem, 14vh, 10rem)', visible = true } = $props();
</script>

<div
  class="progressive-blur"
  class:visible
  style:--progressive-blur-height={height}
  aria-hidden="true"
>
  <span class="blur-layer blur-veil"></span>
  <span class="blur-layer blur-soft"></span>
  <span class="blur-layer blur-medium"></span>
  <span class="blur-layer blur-strong"></span>
  <span class="blur-layer blur-deep"></span>
</div>

<style>
  .progressive-blur {
    position: absolute;
    z-index: 8;
    right: 0;
    bottom: 0;
    left: 0;
    height: var(--progressive-blur-height);
    pointer-events: none;
    visibility: hidden;
    opacity: 0;
    transition:
      opacity var(--dur-fast) var(--ease-out),
      visibility 0s linear var(--dur-fast);
  }

  .progressive-blur.visible {
    visibility: visible;
    opacity: 0.8;
    transition-delay: 0s;
  }

  @media (max-width: 1920px) {
    .progressive-blur.visible {
      opacity: 0.5;
    }
  }

  .progressive-blur::after {
    position: absolute;
    z-index: 2;
    inset: 0;
    background: linear-gradient(
      to bottom,
      transparent 8%,
      color-mix(in srgb, var(--bg) 8%, transparent) 28%,
      color-mix(in srgb, var(--bg) 24%, transparent) 50%,
      color-mix(in srgb, var(--bg) 48%, transparent) 70%,
      color-mix(in srgb, var(--bg) 72%, transparent) 88%,
      var(--bg) 100%
    );
    content: '';
  }

  .blur-layer {
    position: absolute;
    z-index: 1;
    inset: 0;
  }

  .blur-veil {
    -webkit-backdrop-filter: blur(0.6px);
    backdrop-filter: blur(0.6px);
    -webkit-mask-image: linear-gradient(
      to bottom,
      transparent 0%,
      black 18%,
      black 38%,
      transparent 54%
    );
    mask-image: linear-gradient(
      to bottom,
      transparent 0%,
      black 18%,
      black 38%,
      transparent 54%
    );
  }

  .blur-soft {
    -webkit-backdrop-filter: blur(1.5px);
    backdrop-filter: blur(1.5px);
    -webkit-mask-image: linear-gradient(
      to bottom,
      transparent 20%,
      black 39%,
      black 59%,
      transparent 74%
    );
    mask-image: linear-gradient(
      to bottom,
      transparent 20%,
      black 39%,
      black 59%,
      transparent 74%
    );
  }

  .blur-medium {
    -webkit-backdrop-filter: blur(3.5px);
    backdrop-filter: blur(3.5px);
    -webkit-mask-image: linear-gradient(to bottom, transparent 43%, black 61%, black 77%, transparent 89%);
    mask-image: linear-gradient(to bottom, transparent 43%, black 61%, black 77%, transparent 89%);
  }

  .blur-strong {
    -webkit-backdrop-filter: blur(7px);
    backdrop-filter: blur(7px);
    -webkit-mask-image: linear-gradient(to bottom, transparent 62%, black 78%, black 91%, transparent 100%);
    mask-image: linear-gradient(to bottom, transparent 62%, black 78%, black 91%, transparent 100%);
  }

  .blur-deep {
    -webkit-backdrop-filter: blur(13px);
    backdrop-filter: blur(13px);
    -webkit-mask-image: linear-gradient(to bottom, transparent 80%, black 100%);
    mask-image: linear-gradient(to bottom, transparent 80%, black 100%);
  }

</style>
