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
  // Marks the clipped pixels of an image element, in the colours of the native
  // preview (presenter/display.wgsl): a highlight with any channel at 255, a
  // shadow with all three at 10 or less. The host names it in its `filter`.
  let { id, highlights = false, shadows = false } = $props();

  // An eight-pixel tile, with opposite diagonals for the two ends.
  const stripe = (flip) => 'data:image/svg+xml,' + encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">` +
    `<path transform="${flip ? 'translate(8 0) scale(-1 1)' : 'translate(0 0)'}" ` +
    'd="M0 4 4 0H8L0 8ZM4 8 8 4V8Z"/></svg>',
  );
</script>

<svg width="1" height="1" aria-hidden="true" focusable="false">
  <filter {id} x="0" y="0" width="100%" height="100%" color-interpolation-filters="sRGB">
    {#if highlights}
      <feComponentTransfer in="SourceGraphic" result="full">
        <feFuncR type="linear" slope="255" intercept="-254" />
        <feFuncG type="linear" slope="255" intercept="-254" />
        <feFuncB type="linear" slope="255" intercept="-254" />
      </feComponentTransfer>
      <feColorMatrix in="full" result="highlights" values="0 0 0 0 0.9  0 0 0 0 0.16  0 0 0 0 0.2  1 1 1 0 0" />
      <feImage href={stripe(false)} x="0" y="0" width="8" height="8" />
      <feTile />
      <feColorMatrix values="0 0 0 0 0.15  0 0 0 0 0.02  0 0 0 0 0.03  0 0 0 1 0" />
      <feComposite operator="in" in2="highlights" result="dark" />
    {/if}
    {#if shadows}
      <feComponentTransfer in="SourceGraphic" result="above">
        <feFuncR type="linear" slope="255" intercept="-10" />
        <feFuncG type="linear" slope="255" intercept="-10" />
        <feFuncB type="linear" slope="255" intercept="-10" />
      </feComponentTransfer>
      <feColorMatrix in="above" result="shadows" values="0 0 0 0 0.16  0 0 0 0 0.42  0 0 0 0 0.95  -1 -1 -1 1 0" />
      <feImage href={stripe(true)} x="0" y="0" width="8" height="8" />
      <feTile />
      <feColorMatrix values="0 0 0 0 0.66  0 0 0 0 0.8  0 0 0 0 1  0 0 0 1 0" />
      <feComposite operator="in" in2="shadows" result="light" />
    {/if}
    <feMerge>
      <feMergeNode in="SourceGraphic" />
      {#if highlights}<feMergeNode in="highlights" /><feMergeNode in="dark" />{/if}
      {#if shadows}<feMergeNode in="shadows" /><feMergeNode in="light" />{/if}
    </feMerge>
  </filter>
</svg>

<style>
  svg {
    position: absolute;
    pointer-events: none;
  }
</style>
