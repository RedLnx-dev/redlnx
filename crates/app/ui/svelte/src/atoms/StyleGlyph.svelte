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
  let { genre = 'general' } = $props();

  const componentId = $props.id();
  const dotsId = `style-halftone-${componentId}`;
</script>

<svg class="style-glyph" viewBox="0 0 40 40" aria-hidden="true">
  <defs>
    <pattern id={dotsId} width="3.2" height="3.2" patternUnits="userSpaceOnUse">
      <circle class="dot" cx="1.6" cy="1.6" r="0.62" />
    </pattern>
  </defs>
  <rect class="halftone" x="3.4" y="3.4" width="33.2" height="33.2" fill="url(#{dotsId})" />
  <path class="plate" d="M2.5 2.5h35v35h-35z" />
  <path class="corner" d="M2.5 8.5V2.5h6M31.5 2.5h6v6M37.5 31.5v6h-6M8.5 37.5h-6v-6" />

  {#if genre === 'concert'}
    <path class="mark" d="M6 32h28" />
    <path
      class="mark"
      d="M7 32v-6M10.25 32v-12M13.5 32v-19M20 32v-16M23.25 32v-10M26.5 32v-21M29.75 32v-14M33 32v-5"
    />
    <path class="accent" d="M16.75 32V9" />
  {:else if genre === 'wedding'}
    <circle class="mark" cx="15.5" cy="20" r="7.5" />
    <circle class="mark" cx="24.5" cy="20" r="7.5" />
    <path class="accent" d="M20 16.5 23.5 20 20 23.5 16.5 20Z" />
  {:else if genre === 'event'}
    <path class="mark" d="M7 8h18v13H7z" />
    <path class="mark" d="M10.5 12h18v13h-18z" />
    <path class="mark" d="M14 16h18v13H14z" />
    <path class="accent solid" d="M28.5 25.5h3v3h-3z" />
  {:else if genre === 'landscape'}
    <path class="mark" d="M6 30 12 21 16.5 25 22 15.5 27 22.5 34 30" />
    <path class="mark" d="M6 30h28" />
    <path class="accent" d="M27.5 7.5h5v5h-5z" />
  {:else if genre === 'portrait'}
    <path class="mark" d="M20 7.5c3.9 0 6.6 3 6.6 7.2 0 4.7-2.9 8.2-6.6 8.2s-6.6-3.5-6.6-8.2c0-4.2 2.7-7.2 6.6-7.2Z" />
    <path class="mark" d="M8.5 32c0-5.2 5.1-8.4 11.5-8.4S31.5 26.8 31.5 32" />
    <path class="mark" d="M6 32h28" />
    <path class="accent" d="M12 9.6V6.4h3M25 6.4h3v3.2M28 21.2v3.2h-3M15 24.4h-3v-3.2" />
  {:else if genre === 'street'}
    <path class="mark" d="M4 34 17.6 14.5M36 34 22.4 14.5M6 14.5h28" />
    <path class="mark dotted" d="M20 34V16" />
    <circle class="accent solid" cx="20" cy="14.5" r="1.4" />
  {:else if genre === 'sports'}
    <path class="mark" d="M8 32 16 8M14 32 22 8M20 32 28 8" />
    <path class="mark" d="M6 32h28" />
    <path class="accent" d="M26 32 34 8" />
  {:else if genre === 'food'}
    <!-- Fork, plate, knife: the place setting reads as food at a glance. -->
    <path class="mark" d="M6.5 8v6M8.5 8v6M10.5 8v6M6.5 14a2 2 0 0 0 4 0M8.5 16v16" />
    <circle class="mark" cx="20" cy="20" r="7.5" />
    <circle class="accent" cx="20" cy="20" r="4.2" />
    <path class="mark" d="M31.5 8c2.6 2 2.6 9 0 11v13" />
  {:else if genre === 'nostalgic'}
    <!-- A tilted instant print; the red ticks are the date imprint old
         compact film cameras burned into the corner. -->
    <g transform="rotate(-8 20 20)">
      <path class="mark" d="M9 6.5h22v27H9z" />
      <path class="mark" d="M11.5 9h17v17h-17z" />
      <circle class="mark" cx="16.5" cy="14" r="2.2" />
      <path class="mark" d="M11.5 23.5 17 18.5l4 3.5 3.5-3 4 4" />
      <path class="accent" d="M20.5 30h2M23.8 30h2M27 30h1.5" />
    </g>
  {:else if genre === 'macro'}
    <circle class="mark" cx="20" cy="20" r="12" />
    <circle class="mark" cx="20" cy="20" r="8" />
    <circle class="mark" cx="20" cy="20" r="4" />
    <path class="mark" d="M20 5v5M20 30v5M5 20h5M30 20h5" />
    <circle class="accent solid" cx="20" cy="20" r="1.4" />
  {:else}
    <circle class="mark" cx="20" cy="20" r="9" />
    <path class="mark" d="M20 6v6M20 28v6M6 20h6M28 20h6" />
    <circle class="accent solid" cx="20" cy="20" r="1.4" />
  {/if}
</svg>

<style>
  .style-glyph {
    display: block;
    width: 100%;
    height: 100%;
    fill: none;
    stroke-linecap: butt;
    stroke-linejoin: miter;
  }
  .halftone {
    stroke: none;
  }
  .dot {
    fill: var(--border-light);
    stroke: none;
  }
  .plate {
    stroke: var(--border);
    stroke-width: 1;
  }
  .corner {
    stroke: var(--border-light);
    stroke-width: 1.4;
  }
  .mark {
    stroke: currentColor;
    stroke-width: 1.7;
  }
  .accent {
    stroke: var(--primary);
    stroke-width: 1.7;
  }
  .accent.solid {
    fill: var(--primary);
    stroke: none;
  }
  .dotted {
    stroke-dasharray: 1.6 3.4;
  }
</style>
