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
  // One line glyph per job a model does, in the stroke of the menu icons.
  let { task = '', size = 16 } = $props();
</script>

<svg class="model-task-icon" viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">
  {#if task === 'depth'}
    <path d="M12 4l8 4-8 4-8-4z" /><path d="M4 12l8 4 8-4" /><path d="M4 16l8 4 8-4" />
  {:else if task === 'click'}
    <path d="M7 4l10 7-4.5 1 2.8 5.5-2.2 1.1-2.8-5.5L7 16z" />
  {:else if task === 'subject'}
    <circle cx="12" cy="8" r="3.5" /><path d="M5.5 20a6.5 6.5 0 0113 0" />
  {:else if task === 'hair'}
    <path d="M6 20c0-6 2-12 6-15M10 20c0-5 1.5-9 4-12M14 20c0-4 1-7 3-9" />
  {:else if task === 'edge'}
    <circle cx="12" cy="8" r="3.5" stroke-dasharray="2 2" /><path d="M5.5 20a6.5 6.5 0 0113 0" stroke-dasharray="2 2" />
  {:else if task === 'sky'}
    <path d="M7 17h10a4 4 0 00.5-8A5.5 5.5 0 007 10a3.5 3.5 0 000 7z" />
  {:else if task === 'face'}
    <circle cx="12" cy="12" r="8" /><path d="M9 10h.01M15 10h.01M9 15c1.7 1.4 4.3 1.4 6 0" />
  {:else if task === 'upright'}
    <path d="M4 20h16M7 20V8l5-4 5 4v12" /><path d="M12 4v16" />
  {:else if task === 'people'}
    <circle cx="9" cy="8" r="3" /><circle cx="16.5" cy="9.5" r="2.5" /><path d="M3.5 19a5.5 5.5 0 0111 0M14 19a4 4 0 017 0" />
  {:else if task === 'denoise'}
    <path d="M4 12h2M8 9v6M11 6v12M14 9v6M17 11v2M20 12h0" />
  {:else if task === 'scene'}
    <path d="M3 19l6-8 4 5 3-3 5 6z" /><circle cx="16" cy="7" r="2" />
  {:else if task === 'engine'}
    <rect x="7" y="7" width="10" height="10" rx="1.5" /><path d="M10 4v3M14 4v3M10 17v3M14 17v3M4 10h3M4 14h3M17 10h3M17 14h3" />
  {:else if task === 'boost'}
    <path d="M13 3L5 14h6l-1 7 8-11h-6z" />
  {:else if task === 'models'}
    <path d="M12 3l8 4.5v9L12 21l-8-4.5v-9z" /><path d="M4 7.5l8 4.5 8-4.5M12 12v9" />
  {:else if task === 'download'}
    <path d="M12 4v11M7.5 10.5L12 15l4.5-4.5M5 19h14" />
  {:else if task === 'done'}
    <path d="M5 12.5l4.5 4.5L19 7.5" />
  {:else if task === 'info'}
    <circle cx="12" cy="12" r="8.5" /><path d="M12 11v5.5M12 7.8v.4" />
  {:else if task === 'search'}
    <circle cx="10.5" cy="10.5" r="6" /><path d="M15 15l5 5" />
  {:else}
    <rect x="5" y="5" width="14" height="14" rx="2" />
  {/if}
</svg>

<style>
  .model-task-icon {
    display: block;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
