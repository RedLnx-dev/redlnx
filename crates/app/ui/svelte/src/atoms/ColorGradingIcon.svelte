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
  let { kind } = $props();
</script>

<svg class="grading-icon" viewBox="0 0 20 20" aria-hidden="true">
  {#if kind === 'reset'}
    <path d="M3.5 10 A6.5 6.5 0 0 1 15.5 5.5" />
    <polyline points="15.5,2 15.5,5.5 12,5.5" />
    <path d="M16.5 10 A6.5 6.5 0 0 1 4.5 14.5" />
    <polyline points="4.5,18 4.5,14.5 8,14.5" />
  {:else if kind === 'shadows'}
    <path d="M15.5 11.5 A7 7 0 1 1 8.5 4.5 A5.5 5.5 0 0 0 15.5 11.5 Z" />
  {:else if kind === 'midtones'}
    <circle cx="10" cy="10" r="7" />
    <path class="filled" d="M10 3 A7 7 0 0 0 10 17 Z" />
  {:else if kind === 'highlights'}
    <circle cx="10" cy="10" r="3.5" />
    <line x1="10" y1="2" x2="10" y2="4.5" />
    <line x1="10" y1="15.5" x2="10" y2="18" />
    <line x1="2" y1="10" x2="4.5" y2="10" />
    <line x1="15.5" y1="10" x2="18" y2="10" />
    <line x1="4.34" y1="4.34" x2="6.11" y2="6.11" />
    <line x1="13.89" y1="13.89" x2="15.66" y2="15.66" />
    <line x1="15.66" y1="4.34" x2="13.89" y2="6.11" />
    <line x1="6.11" y1="13.89" x2="4.34" y2="15.66" />
  {:else}
    <circle cx="10" cy="10" r="7" />
    <circle cx="10" cy="10" r="2.5" />
    <line x1="10" y1="1" x2="10" y2="4" />
    <line x1="10" y1="16" x2="10" y2="19" />
    <line x1="1" y1="10" x2="4" y2="10" />
    <line x1="16" y1="10" x2="19" y2="10" />
  {/if}
</svg>

<style>
  .grading-icon {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .filled {
    fill: currentColor;
  }
</style>
