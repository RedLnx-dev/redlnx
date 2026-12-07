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
  import { untrack } from 'svelte';

  // The faces of a running pass as a masonry wall in the brand's red: each
  // arrives in a few large blocks and sharpens to a coarse grid, never to a
  // portrait. The wall is the progress bar too: its blocks light up from the
  // left as far as `progress` (0..1) goes, all of them when it is not counted.
  // `faces` holds them 32 x 32 RGB8, end to end; `urls` are pictures to draw
  // when no pass feeds any.
  let { faces = null, urls = [], progress = null } = $props();

  const SIDE = 32;
  // Canvas pixels of a cell, and its side on the page it aims for; a block is
  // one, two or three cells wide.
  const CELL = 8;
  const CELL_CSS = 30;
  const SIZES = [
    [3, 0.1],
    [2, 0.4],
  ];
  // Shares of a block's final grid as it sharpens, and how long each lasts.
  const STEPS = [0.25, 0.5, 1];
  const STEP_MS = 260;
  // A block takes a new face no sooner than this after its last.
  const HOLD_MS = 2200;
  // Faces remembered: a pass of hours shows hundreds of thousands.
  const KNOWN = 256;
  const FALLBACK_RED = [230, 57, 70];

  let canvas = $state(null);
  let width = $state(0);
  let height = $state(0);
  const cols = $derived(Math.max(1, Math.round(width / CELL_CSS)));
  const rows = $derived(Math.max(1, Math.round(height / CELL_CSS)));

  // Each known face's luminance, by a key of its own bytes; null while a
  // picture still loads.
  const known = new Map();
  // The blocks in the order they light up, each { x, y, size, lum, born }.
  let blocks = [];
  let frame = 0;
  let red = FALLBACK_RED;

  const still = () =>
    matchMedia('(prefers-reduced-motion: reduce)').matches || document.documentElement.dataset.motion === 'off';

  // The same wall for the same box: a seeded sequence, not the clock's.
  function sequence(seed) {
    let state = seed >>> 0;
    return () => {
      state = (state + 0x6d2b79f5) >>> 0;
      let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
      mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
      return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
    };
  }

  // Blocks of mixed sizes packed over the whole grid, left to right.
  function pack(columns, lines) {
    const random = sequence(columns * 131 + lines);
    const taken = new Uint8Array(columns * lines);
    const free = (x, y, size) => {
      if (x + size > columns || y + size > lines) return false;
      for (let dy = 0; dy < size; dy += 1) {
        for (let dx = 0; dx < size; dx += 1) if (taken[(y + dy) * columns + x + dx]) return false;
      }
      return true;
    };
    const packed = [];
    for (let y = 0; y < lines; y += 1) {
      for (let x = 0; x < columns; x += 1) {
        if (taken[y * columns + x]) continue;
        const roll = random();
        let size = 1;
        let share = 0;
        for (const [side, chance] of SIZES) {
          share += chance;
          if (roll < share && free(x, y, side)) {
            size = side;
            break;
          }
        }
        for (let dy = 0; dy < size; dy += 1) taken.fill(1, (y + dy) * columns + x, (y + dy) * columns + x + size);
        packed.push({ x, y, size, lum: null, born: -Infinity, turn: x + size / 2 + random() * 1.5 });
      }
    }
    return packed.sort((a, b) => a.turn - b.turn);
  }

  function luminance(rgb) {
    const out = new Float32Array(SIDE * SIDE);
    for (let i = 0; i < out.length; i += 1) {
      out[i] = (0.2126 * rgb[i * 3] + 0.7152 * rgb[i * 3 + 1] + 0.0722 * rgb[i * 3 + 2]) / 255;
    }
    return out;
  }

  const arrival = (now) => (still() ? -Infinity : now + Math.random() * STEP_MS * STEPS.length);
  // How many blocks the progress has reached.
  const reached = () => (progress === null ? blocks.length : Math.round(Math.min(1, Math.max(0, progress)) * blocks.length));

  // The blocks the progress has reached show a face, those beyond it go dark
  // again; once they all do, new faces take the ones lit the longest.
  function settle(arrived = []) {
    const lums = [...known.values()].filter(Boolean);
    if (!blocks.length) return;
    const now = performance.now();
    const lit = reached();
    let changed = false;
    for (let i = 0; i < blocks.length; i += 1) {
      const block = blocks[i];
      if (i >= lit) {
        if (block.lum && block.gone === undefined) {
          block.gone = still() ? -Infinity : now;
          changed = true;
        }
      } else if (block.gone !== undefined) {
        block.gone = undefined;
        changed = true;
      } else if (!block.lum && lums.length) {
        block.lum = lums[(i * 7 + block.size) % lums.length];
        block.born = arrival(now);
        changed = true;
      }
    }
    if (!changed && arrived.length) {
      const byAge = blocks.slice(0, lit).sort((a, b) => a.born - b.born);
      for (let n = 0; n < Math.min(arrived.length, byAge.length); n += 1) {
        if (now - byAge[n].born < HOLD_MS) continue;
        byAge[n].lum = arrived[n];
        byAge[n].born = arrival(now);
      }
    }
    schedule();
  }

  $effect(() => {
    const bytes = faces;
    if (!bytes?.length) return;
    const size = SIDE * SIDE * 3;
    const arrived = [];
    for (let at = 0; at + size <= bytes.length; at += size) {
      const face = bytes.subarray(at, at + size);
      const key = Array.from(face.subarray(0, 24)).join('.');
      if (known.has(key)) continue;
      known.set(key, luminance(face));
      arrived.push(known.get(key));
    }
    // The oldest leave; the blocks that show them keep their own copy.
    for (const key of known.keys()) {
      if (known.size <= KNOWN) break;
      known.delete(key);
    }
    if (arrived.length) settle(arrived);
  });

  $effect(() => {
    if (faces?.length) return;
    for (const url of urls) {
      if (!url || known.has(url)) continue;
      known.set(url, null);
      const image = new Image();
      image.onload = () => {
        const small = new OffscreenCanvas(SIDE, SIDE).getContext('2d');
        small.drawImage(image, 0, 0, SIDE, SIDE);
        const rgba = small.getImageData(0, 0, SIDE, SIDE).data;
        const rgb = new Uint8Array(SIDE * SIDE * 3);
        for (let i = 0; i < SIDE * SIDE; i += 1) rgb.set(rgba.subarray(i * 4, i * 4 + 3), i * 3);
        known.set(url, luminance(rgb));
        settle([known.get(url)]);
      };
      image.onerror = () => known.delete(url);
      image.src = url;
    }
  });

  // The wall follows the box.
  $effect(() => {
    if (!canvas) return;
    canvas.width = cols * CELL;
    canvas.height = rows * CELL;
    const colour = getComputedStyle(canvas).getPropertyValue('--primary').trim().match(/^#([0-9a-f]{6})$/i);
    red = colour ? [0, 2, 4].map((at) => Number.parseInt(colour[1].slice(at, at + 2), 16)) : FALLBACK_RED;
    blocks = pack(cols, rows);
    untrack(settle);
  });

  $effect(() => {
    void progress;
    untrack(settle);
  });

  function schedule() {
    if (!frame) frame = requestAnimationFrame(draw);
  }

  function draw(now) {
    frame = 0;
    if (!canvas || !blocks.length) return;
    const context = canvas.getContext('2d');
    const image = context.createImageData(canvas.width, canvas.height);
    const data = image.data;
    for (let at = 3; at < data.length; at += 4) data[at] = 255;
    let moving = false;
    for (const block of blocks) {
      const side = block.size * CELL;
      // The last pixel of a block is the gap to the next.
      const drawn = side - 1;
      // A block on its way out runs the steps backwards, then holds no face.
      const leaving = block.gone === undefined ? null : now - block.gone;
      if (leaving !== null && leaving >= STEP_MS * STEPS.length) {
        block.lum = null;
        block.gone = undefined;
      }
      const age = leaving === null || !block.lum ? now - block.born : STEP_MS * STEPS.length - leaving;
      const step = Math.min(STEPS.length - 1, Math.max(0, Math.floor(age / STEP_MS)));
      if (block.lum && (leaving !== null || age < STEP_MS * STEPS.length)) moving = true;
      const cells = Math.max(1, Math.round(side * STEPS[step]));
      for (let y = 0; y < drawn; y += 1) {
        const cy = Math.floor((y * cells) / side);
        for (let x = 0; x < drawn; x += 1) {
          let light = 0.045;
          if (block.lum && age >= 0) {
            const cx = Math.floor((x * cells) / side);
            const sx = Math.min(SIDE - 1, Math.floor(((cx + 0.5) * SIDE) / cells));
            const sy = Math.min(SIDE - 1, Math.floor(((cy + 0.5) * SIDE) / cells));
            light = 0.1 + 0.9 * block.lum[sy * SIDE + sx];
          }
          const at = ((block.y * CELL + y) * canvas.width + block.x * CELL + x) * 4;
          data[at] = red[0] * light;
          data[at + 1] = red[1] * light;
          data[at + 2] = red[2] * light;
        }
      }
    }
    context.putImageData(image, 0, 0);
    if (moving) schedule();
  }

  $effect(() => () => cancelAnimationFrame(frame));
</script>

<div class="face-mosaic" bind:clientWidth={width} bind:clientHeight={height} aria-hidden="true">
  <canvas bind:this={canvas}></canvas>
</div>

<style>
  .face-mosaic {
    position: absolute;
    inset: 0;
    overflow: hidden;
  }

  canvas {
    display: block;
    width: 100%;
    height: 100%;
    image-rendering: pixelated;
  }
</style>
