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
  // The develop rail modes' glyphs, shared by Manual's mode menu and Mood's tools.
  import MaskTypeIcon from './MaskTypeIcon.svelte';

  let { mode } = $props();
</script>

{#if mode === 'masks'}
  <MaskTypeIcon type="Radial" />
{:else}
  <svg class="rail-mode-icon" viewBox="0 0 18 18" aria-hidden="true">
    {#if mode === 'edit'}
      <path d="M3 5h12M3 9h12M3 13h12" />
      <circle cx="7" cy="5" r="1.5" />
      <circle cx="11" cy="9" r="1.5" />
      <circle cx="6" cy="13" r="1.5" />
    {:else if mode === 'color'}
      <circle cx="9" cy="6.2" r="3.8" />
      <circle cx="6.2" cy="11.2" r="3.8" />
      <circle cx="11.8" cy="11.2" r="3.8" />
    {:else if mode === 'styles'}
      <rect x="2.8" y="5.5" width="8.5" height="8.5" />
      <path d="M6.7 5.5V3h8.5v8.5h-2.5" />
    {:else if mode === 'retouch'}
      <path d="M2.8 12.2 9.2 5.8a1.2 1.2 0 0 1 1.7 0l3.3 3.3a1.2 1.2 0 0 1 0 1.7l-5.7 5.7H5.6Z" />
      <path d="m5.9 9.1 5 5M8.5 16.5h7M14.6 1.5v3.2M13 3.1h3.2" />
    {:else}
      <path d="M3 6h9v9m3-4H6V3M3 13h3v3M12 3v3h3" />
    {/if}
  </svg>
{/if}

<style>
  .rail-mode-icon {
    display: block;
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
