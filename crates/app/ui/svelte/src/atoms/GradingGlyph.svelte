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
  const STAR = 'M8 1l2.1 4.4 4.9.7-3.5 3.4.8 4.8L8 12l-4.3 2.3.8-4.8L1 6.1l4.9-.7z';
  const FLAG = 'M4 2v12M4 3h8v6H4';
  const REJECT = 'M6 4.5l4 3M10 4.5l-4 3';
  const SLASH = 'M2.5 13.5l11-11';

  let { kind, value = 0, tone = null, clear = false, size = 12 } = $props();

  const filled = $derived(kind === 'rating' ? Number(value) > 0 : Number(value) === 1);
</script>

<svg class="glyph" viewBox="0 0 16 16" width={size} height={size} aria-hidden="true">
  {#if kind === 'color'}
    <circle cx="8" cy="8" r="5.6" style:fill={Number(value) ? tone : 'none'} />
  {:else if kind === 'rating'}
    <path d={STAR} class:filled />
  {:else}
    <path d={FLAG} class:filled />
    {#if Number(value) === -1}
      <path d={REJECT} />
    {/if}
  {/if}
  {#if clear}
    <path d={SLASH} />
  {/if}
</svg>

<style>
  .glyph {
    flex: 0 0 auto;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .filled {
    fill: currentColor;
  }
</style>
