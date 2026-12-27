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
  // One glyph per develop rail section, keyed by the section id.
  let { id } = $props();
</script>

<svg class="section-icon" viewBox="0 0 16 16" aria-hidden="true">
  {#if id === 'navigator'}
    <path d="M2 3.5h12v9H2z" />
    <path d="M6 6.5h5v3.5H6z" />
  {:else if id === 'histogram'}
    <path d="M2 13.5h12" />
    <path d="M2.5 13.5c1.6-.3 1.8-8.5 3.5-8.5s1.6 5 3 5 1.3-2.5 2.4-2.5 1.2 6 2.1 6" />
  {:else if id === 'video-scopes'}
    <path d="M1.5 8h2.5l1.5-4.5L8 12.5l2-7 1.5 2.5h3" />
  {:else if id === 'history'}
    <path d="M3 8a5 5 0 1 0 1.6-3.7" />
    <path d="M2.5 2.5v2.8h2.8M8 5.5V8l2 1.2" />
  {:else if id === 'profile'}
    <path d="M2 5.5h2.5l1-1.5h5l1 1.5H14v7H2z" />
    <circle cx="8" cy="8.8" r="2.2" />
  {:else if id === 'styles'}
    <path d="M2.5 5h7.5v7.5H2.5zM6 2.5h7.5V10" />
    <path d="M12.5 11.5v3M11 13h3" />
  {:else if id === 'film-negative'}
    <rect x="2" y="3" width="12" height="10" rx="1" />
    <path d="M2 5.4h12M2 10.6h12M5 3v2.4M8 3v2.4M11 3v2.4M5 10.6V13M8 10.6V13M11 10.6V13" />
  {:else if id === 'basic'}
    <path d="M2 10.5h12" />
    <path d="M2.5 8.5v2M5.25 9.2v1.3M8 7v3.5M10.75 9.2v1.3M13.5 8.5v2" />
    <path d="M8 4.8 6.4 2.8h3.2Z" fill="currentColor" stroke="none" />
  {:else if id === 'tone-curve'}
    <rect x="2" y="2" width="12" height="12" rx="1" stroke-opacity="0.45" />
    <path d="M2.8 13.2C6 13.2 6.5 8 8 8s2-5.2 5.2-5.2" />
    <circle cx="8" cy="8" r="1.4" fill="currentColor" stroke="none" />
  {:else if id === 'hsl'}
    <circle cx="8" cy="5.8" r="3.3" />
    <circle cx="5.6" cy="10" r="3.3" />
    <circle cx="10.4" cy="10" r="3.3" />
  {:else if id === 'color-grading'}
    <circle cx="8" cy="8" r="5.8" />
    <circle cx="8" cy="8" r="1.6" />
    <path d="M8 2.2v2.2M8 11.6v2.2M2.2 8h2.2M11.6 8h2.2" />
  {:else if id === 'point-color'}
    <path d="M2 8h4M10 8h4M8 3v2M8 11v2" />
    <circle cx="8" cy="8" r="2" />
  {:else if id === 'detail'}
    <circle cx="7" cy="7" r="4.4" />
    <path d="M10.3 10.3 14 14" />
  {:else if id === 'aberration'}
    <circle cx="6.4" cy="8" r="4.2" />
    <circle cx="9.6" cy="8" r="4.2" />
  {:else if id === 'lens-blur'}
    <path d="M8 2 13.2 5v6L8 14 2.8 11V5Z" />
    <circle cx="8" cy="8" r="2.1" />
  {:else if id === 'effects'}
    <rect x="2" y="3.5" width="12" height="9" rx="1" />
    <ellipse cx="8" cy="8" rx="3.4" ry="2.4" />
  {:else if id === 'calibration'}
    <circle cx="8" cy="8" r="4.2" />
    <path d="M8 1.5v3.5M8 11v3.5M1.5 8H5M11 8h3.5" />
  {:else if id === 'metadata'}
    <path d="M4 2.5h5.5L12 5v8.5H4z" />
    <path d="M6 8h4M6 10.5h4" />
  {/if}
</svg>

<style>
  .section-icon {
    display: block;
    flex: none;
    width: var(--space-md);
    height: var(--space-md);
    color: var(--text-muted);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
