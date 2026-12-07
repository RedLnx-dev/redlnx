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
  // One glyph per background job of the status dialog, keyed like JOB_DEFS.
  let { name = '', size = 16 } = $props();
</script>

<svg class="job-icon" viewBox="0 0 16 16" width={size} height={size} aria-hidden="true">
  {#if name === 'export'}
    <path d="M6.5 3H3v10h10V9.5M9 3h4v4M13 3 7.5 8.5" />
  {:else if name === 'hot-folder'}
    <path d="M2 4h4l1.4 1.6H14V13H2zM8 7.5v3.6M6.5 9.6 8 11.1l1.5-1.5" />
  {:else if name === 'photo-merge'}
    <path d="M2.5 5.5h7v7.5h-7zM6.5 5.5V2.5h7V10h-4" />
  {:else if name === 'geotag'}
    <path d="M8 14s4.5-4.2 4.5-7.6a4.5 4.5 0 0 0-9 0C3.5 9.8 8 14 8 14z" />
    <circle cx="8" cy="6.4" r="1.6" />
  {:else if name === 'catalog-import'}
    <ellipse cx="8" cy="4" rx="5" ry="1.8" />
    <path d="M3 4v8c0 1 2.2 1.8 5 1.8s5-.8 5-1.8V4M3 8c0 1 2.2 1.8 5 1.8s5-.8 5-1.8" />
  {:else if name === 'import'}
    <path d="M2.5 9.5V13h11V9.5M8 2.5v7M5 6.5l3 3 3-3" />
  {:else if name === 'fingerprint'}
    <path d="M2 3.5h5v9H2zM9 3.5h5v9H9zM4.5 6.5v3M11.5 6.5v3" />
  {:else if name === 'previews'}
    <path d="M2.5 2.5h4.5V7H2.5zM9 2.5h4.5V7H9zM2.5 9h4.5v4.5H2.5zM9 9h4.5v4.5H9z" />
  {:else if name === 'denoise-precompute'}
    <path d="M9.2 1.8 3.6 9h4l-1 5.2L12.4 7h-4z" />
  {:else if name === 'missing-scan'}
    <circle cx="7" cy="7" r="4.5" />
    <path d="M10.3 10.3 14 14M7 4.8v2.6M7 9.2v.1" />
  {:else if name === 'embedding'}
    <circle cx="7" cy="7" r="4.5" />
    <path d="M10.3 10.3 14 14M5 7h4" />
  {:else if name === 'semantic'}
    <path d="M8 2.2 9.4 6.6 13.8 8 9.4 9.4 8 13.8 6.6 9.4 2.2 8 6.6 6.6Z" />
  {:else if name === 'faces-embed'}
    <circle cx="8" cy="5.5" r="2.6" />
    <path d="M3 13.8c.6-2.7 2.6-4.1 5-4.1s4.4 1.4 5 4.1" />
  {:else if name === 'training'}
    <circle cx="8" cy="8" r="5.8" />
    <circle cx="8" cy="8" r="2.4" />
  {:else if name === 'download'}
    <path d="M8 2.5v7.5M4.8 7 8 10.2 11.2 7M3 13.5h10" />
  {:else if name === 'engine-compile'}
    <path d="M4.5 4.5h7v7h-7zM6.5 2v2.5M9.5 2v2.5M6.5 11.5V14M9.5 11.5V14M2 6.5h2.5M2 9.5h2.5M11.5 6.5H14M11.5 9.5H14" />
  {:else}
    <path d="M2.5 4.5h11M2.5 11.5h11" />
    <circle cx="6" cy="4.5" r="1.5" />
    <circle cx="10" cy="11.5" r="1.5" />
  {/if}
</svg>

<style>
  .job-icon {
    display: block;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
