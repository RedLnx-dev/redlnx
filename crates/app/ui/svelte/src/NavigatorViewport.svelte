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
  // Press inside the viewport box pans; outside (or with the whole frame in
  // view) drags a zoom rectangle; a click recentres; double-click fits. The
  // overlay svg covers the letterboxed <img>, so drawing and hit-testing share
  // one measurement.
  let {
    src = '',
    imageWidth = 3,
    imageHeight = 2,
    viewport = { x: 0, y: 0, width: 1, height: 1 },
    label = '',
    oncenter,
    onzoombox,
    onreset,
  } = $props();

  // Below this the drag is a click, not a rectangle: in normalised image units,
  // so it does not change meaning with the panel's width.
  const MARQUEE_MIN = 0.03;

  let stage = $state(null);
  let stageBox = $state({ width: 0, height: 0 });
  let dragging = $state(false);
  let dragOffset = { x: 0, y: 0 };
  let marquee = $state(null);

  $effect(() => {
    if (!stage) return;
    const observer = new ResizeObserver(([entry]) => {
      const rect = entry.contentRect;
      stageBox = { width: rect.width, height: rect.height };
    });
    observer.observe(stage);
    return () => observer.disconnect();
  });

  /// Where the photo actually sits inside the frame, in frame pixels.
  const content = $derived.by(() => {
    const { width, height } = stageBox;
    const aspect = imageWidth > 0 && imageHeight > 0 ? imageWidth / imageHeight : 1.5;
    if (!(width > 0) || !(height > 0)) return { left: 0, top: 0, width: 0, height: 0 };
    if (width / height > aspect) {
      const fitted = height * aspect;
      return { left: (width - fitted) / 2, top: 0, width: fitted, height };
    }
    const fitted = width / aspect;
    return { left: 0, top: (height - fitted) / 2, width, height: fitted };
  });

  // No rectangle when the whole frame is on screen.
  const wholeFrame = $derived(viewport.width >= 1 && viewport.height >= 1);

  const box = $derived({
    x: viewport.x * imageWidth,
    y: viewport.y * imageHeight,
    width: viewport.width * imageWidth,
    height: viewport.height * imageHeight,
  });

  const marqueeBox = $derived(
    marquee
      ? {
          x: Math.min(marquee.x0, marquee.x1) * imageWidth,
          y: Math.min(marquee.y0, marquee.y1) * imageHeight,
          width: Math.abs(marquee.x1 - marquee.x0) * imageWidth,
          height: Math.abs(marquee.y1 - marquee.y0) * imageHeight,
        }
      : null,
  );

  function clamp01(value) {
    return Math.max(0, Math.min(1, value));
  }

  function pointFor(clientX, clientY) {
    const rect = stage?.getBoundingClientRect();
    if (!rect || !(content.width > 0) || !(content.height > 0)) return;
    return {
      x: clamp01((clientX - rect.left - content.left) / content.width),
      y: clamp01((clientY - rect.top - content.top) / content.height),
    };
  }

  function setCenter(clientX, clientY) {
    const point = pointFor(clientX, clientY);
    if (!point) return;
    oncenter?.({ x: point.x - dragOffset.x, y: point.y - dragOffset.y });
  }

  function onPointerDown(event) {
    const point = pointFor(event.clientX, event.clientY);
    if (!point) return;
    const inside =
      !wholeFrame &&
      point.x >= viewport.x &&
      point.x <= viewport.x + viewport.width &&
      point.y >= viewport.y &&
      point.y <= viewport.y + viewport.height;
    stage?.setPointerCapture?.(event.pointerId);
    if (inside) {
      const center = {
        x: viewport.x + viewport.width / 2,
        y: viewport.y + viewport.height / 2,
      };
      dragOffset = { x: point.x - center.x, y: point.y - center.y };
      dragging = true;
      setCenter(event.clientX, event.clientY);
      return;
    }
    marquee = { x0: point.x, y0: point.y, x1: point.x, y1: point.y };
  }

  function onPointerMove(event) {
    if (dragging) {
      setCenter(event.clientX, event.clientY);
      return;
    }
    if (!marquee) return;
    const point = pointFor(event.clientX, event.clientY);
    if (point) marquee = { ...marquee, x1: point.x, y1: point.y };
  }

  function onPointerEnd(event) {
    const pending = marquee;
    dragging = false;
    dragOffset = { x: 0, y: 0 };
    marquee = null;
    if (stage?.hasPointerCapture?.(event.pointerId)) {
      stage.releasePointerCapture(event.pointerId);
    }
    if (!pending) return;
    const width = Math.abs(pending.x1 - pending.x0);
    const height = Math.abs(pending.y1 - pending.y0);
    if (width < MARQUEE_MIN || height < MARQUEE_MIN) {
      // Too small to be a rectangle: the old click-to-recentre.
      setCenter(event.clientX, event.clientY);
      return;
    }
    onzoombox?.({
      x: Math.min(pending.x0, pending.x1),
      y: Math.min(pending.y0, pending.y1),
      width,
      height,
    });
  }

  function onKeyDown(event) {
    const stepX = Math.max(viewport.width * 0.12, 0.02);
    const stepY = Math.max(viewport.height * 0.12, 0.02);
    const centerX = viewport.x + viewport.width / 2;
    const centerY = viewport.y + viewport.height / 2;
    if (event.key === 'ArrowLeft') oncenter?.({ x: centerX - stepX, y: centerY });
    else if (event.key === 'ArrowRight') oncenter?.({ x: centerX + stepX, y: centerY });
    else if (event.key === 'ArrowUp') oncenter?.({ x: centerX, y: centerY - stepY });
    else if (event.key === 'ArrowDown') oncenter?.({ x: centerX, y: centerY + stepY });
    else return;
    event.preventDefault();
  }
</script>

<div class="navigator-stage">
  {#if src}
    <button
      bind:this={stage}
      class="navigator-surface"
      class:is-dragging={dragging}
      type="button"
      aria-label={label}
      onpointerdown={onPointerDown}
      onpointermove={onPointerMove}
      onpointerup={onPointerEnd}
      onpointercancel={onPointerEnd}
      ondblclick={() => onreset?.()}
      onkeydown={onKeyDown}
    >
      <img class="navigator-photo" {src} alt="" draggable="false" />
      <svg
        class="navigator-overlay"
        style:left={`${content.left}px`}
        style:top={`${content.top}px`}
        style:width={`${content.width}px`}
        style:height={`${content.height}px`}
        viewBox="0 0 {imageWidth} {imageHeight}"
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        {#if !wholeFrame}
          <rect
            class="navigator-viewport-contrast"
            x={box.x}
            y={box.y}
            width={box.width}
            height={box.height}
            vector-effect="non-scaling-stroke"
          />
          <rect
            class="navigator-viewport"
            x={box.x}
            y={box.y}
            width={box.width}
            height={box.height}
            vector-effect="non-scaling-stroke"
          />
        {/if}
        {#if marqueeBox}
          <rect
            class="navigator-marquee"
            x={marqueeBox.x}
            y={marqueeBox.y}
            width={marqueeBox.width}
            height={marqueeBox.height}
            vector-effect="non-scaling-stroke"
          />
        {/if}
      </svg>
    </button>
  {/if}
</div>

<style>
  /* One height, whatever the photo. Sizing the frame to the photo made the rail
     jump every time a portrait followed a landscape and pushed the scopes under
     it off the panel; a portrait gets bands down the sides instead. */
  .navigator-stage {
    position: relative;
    flex: none;
    width: calc(100% - var(--space-2xs) * 2);
    aspect-ratio: 3 / 2;
    box-sizing: border-box;
    margin-inline: var(--space-2xs);
    overflow: hidden;
    background: var(--media-bg);
    border-radius: var(--radius-lg);
    corner-shape: squircle;
  }
  /* Out of flow, and that is the whole point: `aspect-ratio` only decides the
     height of a box nothing inside is pushing against, and an in-flow child
     carrying the photo's own aspect pushed it every time - the frame silently
     took the shape of the photo and grew down over the panels beneath it. */
  .navigator-surface {
    position: absolute;
    display: block;
    inset: 0;
    padding: 0;
    border: 0;
    background: transparent;
    touch-action: none;
    cursor: crosshair;
    user-select: none;
  }
  .navigator-photo {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
    pointer-events: none;
  }
  .navigator-overlay {
    position: absolute;
    overflow: visible;
    pointer-events: none;
  }
  .navigator-surface.is-dragging {
    cursor: grabbing;
  }
  .navigator-surface:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  /* No fill: the accent veil tinted the photo it is meant to help you read, and
     the accent itself read as an error state on a frame nobody had broken. The
     dark trace underneath is what keeps the light outline visible on a bright
     frame, where a thin pale stroke alone disappears. */
  .navigator-viewport {
    fill: none;
    stroke: var(--text-bright);
    stroke-width: 2px;
  }
  .navigator-viewport-contrast {
    fill: none;
    stroke: var(--overlay-track-border);
    stroke-width: 4px;
  }
  /* No transition on the rectangle. x/y/width/height are SVG GEOMETRY, not
     compositor properties: animating them relayouts the overlay every frame,
     and on a strip that is decoding thumbnails at the same time the result is
     the opposite of smooth. */
  .navigator-marquee {
    fill: none;
    stroke: var(--primary);
    stroke-width: 1px;
    stroke-dasharray: 4 3;
  }
</style>
