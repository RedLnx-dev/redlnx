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
  let { type } = $props();
</script>

<svg class="mask-type-icon" viewBox="0 0 18 18" aria-hidden="true">
  {#if type === 'Subject' || type === 'People'}
    <circle cx="9" cy="6" r="2.5" />
    <path d="M4.5 15c.4-3 2-4.5 4.5-4.5s4.1 1.5 4.5 4.5" />
  {:else if type === 'Object'}
    <rect x="3" y="3" width="12" height="12" stroke-dasharray="2 2" />
    <circle cx="9" cy="9" r="2.5" />
  {:else if type === 'Background'}
    <rect x="2.5" y="2.5" width="13" height="13" />
    <circle cx="9" cy="7" r="2" />
    <path d="M5.5 14c.5-2.4 1.7-3.5 3.5-3.5s3 1.1 3.5 3.5" />
  {:else if type === 'Sky'}
    <path d="M5.2 13.5h8.1a2.75 2.75 0 0 0 .4-5.46 4.25 4.25 0 0 0-8.1-1A3.25 3.25 0 0 0 5.2 13.5Z" />
  {:else if type === 'Mountains'}
    <path d="M2.5 14.5 7 6.5l2.6 4.2 1.9-2.7 4 6.5Z" />
  {:else if type === 'Water'}
    <path d="M2.5 7.5c1.6-1.4 3.2-1.4 4.3 0s2.9 1.4 4.4 0 2.9-1.4 4.3 0M2.5 11.5c1.6-1.4 3.2-1.4 4.3 0s2.9 1.4 4.4 0 2.9-1.4 4.3 0" />
  {:else if type === 'Vegetation'}
    <circle cx="9" cy="7" r="4" />
    <path d="M9 11v4.5" />
  {:else if type === 'NaturalGround'}
    <path d="M2.5 11c2-1.5 4-1.5 6.5 0s4.5 1.5 6.5 0M2.5 14.5h13" />
  {:else if type === 'ArtificialGround'}
    <path d="M6.5 15.5 8 3.5M11.5 15.5 10 3.5M9 6v1.5M9 10v1.5M9 14v1" />
  {:else if type === 'Architecture'}
    <path d="M3.5 15.5v-8L9 3.5l5.5 4v8M7.5 15.5V11h3v4.5" />
  {:else if type === 'Click'}
    <path d="M2.5 6.5v-4h4M11.5 2.5h4v4M15.5 11.5v4h-4M6.5 15.5h-4v-4" /><circle class="filled" cx="9" cy="9" r="1.2" />
  {:else if type === 'Radial'}
    <circle cx="9" cy="9" r="6" />
    <circle cx="9" cy="9" r="2.5" />
  {:else if type === 'Linear'}
    <path d="M3 14 14 3M6 15 15 6M3 9 9 3" />
  {:else if type === 'Brush'}
    <path d="m4 13 8.8-9 1.4 1.4-9 8.8L3 15l1-2Z" />
  {:else if type === 'ColorRange'}
    <path d="M14.8 3.2a1.9 1.9 0 0 0-2.7 0l-1.7 1.7 2.7 2.7 1.7-1.7a1.9 1.9 0 0 0 0-2.7Z" />
    <path d="M9.6 5.7 12.3 8.4l-6.6 6.6-3.2.5.5-3.2Z" />
  {:else if type === 'LuminanceRange'}
    <circle cx="9" cy="9" r="6" />
    <path class="filled" d="M9 3a6 6 0 0 1 0 12Z" />
  {:else if type === 'DepthRange'}
    <path d="M2.5 14.5h13M4.5 11h9M6.5 7.5h5M8.5 4h1" />
  {:else if type === 'Range'}
    <path d="M3 4.5h12M3 9h12M3 13.5h12" />
    <circle cx="6" cy="4.5" r="1.5" />
    <circle cx="12" cy="9" r="1.5" />
    <circle cx="8" cy="13.5" r="1.5" />
  {:else}
    <rect x="3" y="3" width="12" height="12" />
  {/if}
</svg>

<style>
  .mask-type-icon {
    display: block;
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .filled { fill: currentColor; }
</style>
