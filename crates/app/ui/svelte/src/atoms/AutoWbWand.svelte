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
  // The auto white balance glyph: a Swiss calibration cross inside broken corners.
  // Normal keeps the cross neutral; Pro lights it in the brand accent. `celebrate`
  // counts switches to Pro so each one snaps the frame cleanly without moving on mount.
  // Busy, an animated image of the glyph with its cross pulsing (styles/loops.css)
  // takes the vector's place.
  let { pro = false, busy = false, celebrate = 0 } = $props();
</script>

<svg class="wb-cal" class:pro class:busy viewBox="0 0 16 16" aria-hidden="true">
  <path class="frame" d="M2 5V2h3M11 2h3v3M14 11v3h-3M5 14H2v-3" />
  {#key celebrate}
    <path class="cross" class:snap={pro && celebrate > 0} d="M8 4.2v7.6M4.2 8h7.6" />
  {/key}
</svg>

<style>
  .wb-cal {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: square;
  }
  .frame {
    opacity: 0.55;
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .cross {
    transform-box: fill-box;
    transform-origin: center;
    transition:
      stroke var(--dur-fade) var(--ease-hover),
      opacity var(--dur-fade) var(--ease-out);
  }
  .pro .frame {
    opacity: 0.85;
  }
  .pro .cross {
    stroke: var(--primary);
  }
  .cross.snap {
    animation: cal-snap var(--dur-base) var(--ease-out);
  }
  .wb-cal.busy {
    background-position: center;
    background-repeat: no-repeat;
    background-size: 100% 100%;
  }
  .busy path {
    visibility: hidden;
  }
  @keyframes cal-snap {
    0% { transform: scale(0.75); opacity: 0.5; }
    60% { transform: scale(1.12); opacity: 1; }
    100% { transform: scale(1); }
  }
  @media (prefers-reduced-motion: reduce) {
    .cross.snap {
      animation: none;
    }
  }
  :global(:root[data-motion='off']) .cross.snap {
    animation: none;
  }
</style>
