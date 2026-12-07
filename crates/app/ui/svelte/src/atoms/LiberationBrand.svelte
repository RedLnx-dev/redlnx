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
  import { onMount } from 'svelte';
  import { ASCII_RED, ASCII_LNX, BRAND_SYMBOL_URL } from '../lib/liberation-bridge.js';
  let { mark = false, square = false } = $props();
  let white = $state('');
  let red = $state('');
  onMount(() => {
    if (!mark) return;
    const image = new Image();
    image.onload = () => {
      const canvas = document.createElement('canvas');
      canvas.width = 64; canvas.height = square ? 64 : 40;
      const context = canvas.getContext('2d', { willReadFrequently: true });
      if (!context) return;
      context.drawImage(image, 0, 0, 64, canvas.height);
      const pixels = context.getImageData(0, 0, 64, canvas.height).data;
      let light = '', accent = '';
      for (let y = 0; y < canvas.height; y++) {
        for (let x = 0; x < 64; x++) {
          const i = (y * 64 + x) * 4;
          const alpha = pixels[i + 3] / 255;
          const glyph = alpha < .12 ? ' ' : '.:+*#@'[Math.min(5, Math.floor(alpha * 4 + ((x * 7 + y * 11) % 5) / 4))];
          const isRed = pixels[i] > pixels[i + 1] * 1.4;
          light += isRed ? ' ' : glyph;
          accent += isRed ? glyph : ' ';
        }
        light += '\n'; accent += '\n';
      }
      white = light; red = accent;
    };
    image.src = BRAND_SYMBOL_URL;
    return () => { image.onload = null; };
  });
</script>
{#if mark}
  <div class="lynx-ascii" aria-hidden="true"><pre>{white}</pre><pre class="ink-red">{red}</pre></div>
{:else}
  <div class="ascii-brand" role="img" aria-label="RedLnx"><pre class="ascii-red" aria-hidden="true">{ASCII_RED}</pre><pre aria-hidden="true">{ASCII_LNX}</pre></div>
{/if}
