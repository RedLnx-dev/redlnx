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

<script module>
  // A live feTurbulence filter is evaluated on the CPU on every repaint of the
  // layer that holds it, which at a 2x device scale costs hundreds of ms per
  // frame of any animation nearby. The same noise is rasterized once into a
  // seamless tile (stitchTiles) and painted as a plain repeating bitmap.
  const TILE_PX = 256;
  const tiles = new Map();

  function noiseTile(frequency, octaves, seed) {
    const scale = Math.max(1, Math.ceil(window.devicePixelRatio || 1));
    const key = `${frequency}|${octaves}|${seed}|${scale}`;
    if (!tiles.has(key)) tiles.set(key, rasterize(frequency, octaves, seed, scale));
    return tiles.get(key);
  }

  async function rasterize(frequency, octaves, seed, scale) {
    const size = TILE_PX * scale;
    const source =
      `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 ${TILE_PX} ${TILE_PX}">` +
      '<filter id="n" x="0" y="0" width="100%" height="100%">' +
      `<feTurbulence type="fractalNoise" baseFrequency="${frequency}" numOctaves="${octaves}" seed="${seed}" stitchTiles="stitch"/>` +
      '<feColorMatrix type="saturate" values="0"/>' +
      '<feComponentTransfer><feFuncA type="linear" slope="0.72"/></feComponentTransfer>' +
      '</filter><rect width="100%" height="100%" filter="url(#n)"/></svg>';
    const image = new Image();
    image.src = `data:image/svg+xml,${encodeURIComponent(source)}`;
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width = size;
    canvas.height = size;
    canvas.getContext('2d').drawImage(image, 0, 0);
    const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/png'));
    if (!blob) throw new Error('noise tile encoding failed');
    return URL.createObjectURL(blob);
  }
</script>

<script>
  let {
    frequency = 0.3,
    octaves = 3,
    seed = 7,
    opacity = 0.18,
    blend = 'overlay',
  } = $props();

  let tile = $state(null);

  $effect(() => {
    let current = true;
    noiseTile(frequency, octaves, seed).then(
      (url) => {
        if (current) tile = url;
      },
      (error) => console.warn('noise texture unavailable', error),
    );
    return () => {
      current = false;
    };
  });
</script>

<div
  class="noise-texture"
  style:--noise-opacity={opacity}
  style:--noise-blend={blend}
  style:--noise-tile={tile ? `url(${tile})` : 'none'}
  style:--noise-tile-size="{TILE_PX}px"
  aria-hidden="true"
></div>

<style>
  .noise-texture {
    position: absolute;
    z-index: 0;
    inset: 0;
    border-radius: inherit;
    background-image: var(--noise-tile);
    background-size: var(--noise-tile-size);
    opacity: var(--noise-opacity);
    mix-blend-mode: var(--noise-blend);
    pointer-events: none;
  }
</style>
