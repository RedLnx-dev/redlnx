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
  // A small photo in one of the frames a print can have, or in none.
  let { part = '', colour = 'transparent' } = $props();

  // Where the picture stands in the 32 by 40 figure, by the frame around it.
  const INSET = { outline: 2, border: 5, mat: 8 };
  const at = $derived(INSET[part] ?? 1);
</script>

<svg viewBox="0 0 32 40" aria-hidden="true">
  {#if part}<rect class="around" x="1" y="1" width="30" height="38" style:fill={colour} />{/if}
  <rect class="picture" x={at} y={at} width={32 - at * 2} height={40 - at * 2} />
  {#if part === 'mat'}<rect class="line" x="6.5" y="6.5" width="19" height="27" />{/if}
</svg>

<style>
  svg {
    width: var(--space-xl);
    height: auto;
  }
  .around {
    stroke: var(--border-light);
    stroke-width: 0.5;
  }
  .picture {
    fill: var(--text-muted);
  }
  .line {
    fill: none;
    stroke: var(--text-muted);
    stroke-width: 0.5;
  }
</style>
