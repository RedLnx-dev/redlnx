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
  import { clampNumber as clamp } from '../../shared/utils.js';
  /// `get_mask_preview` answer as `{ status, width, height, weights, reason }`.
  /// Ready: bytes, `[width, height]` u32 LE then one byte per pixel (a number
  /// array on the IPC message fallback). Otherwise its JSON status as is.
  export function maskPreviewOf(payload) {
    if (!(payload instanceof ArrayBuffer) && !Array.isArray(payload)) return payload;
    const bytes = payload instanceof ArrayBuffer ? new Uint8Array(payload) : Uint8Array.from(payload);
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const width = view.getUint32(0, true);
    const height = view.getUint32(4, true);
    return { status: 'ready', width, height, weights: bytes.subarray(8, 8 + width * height), reason: null };
  }
</script>

<script>
  import { manualEdit, selectReadable } from './lib/store-bridge.js';
  import { maskUiState, OVERLAY_OPACITY } from './lib/mask-ui-state.svelte.js';
  import {
    maskData, maskId, maskOverlaySignature, maskType, OVERLAY_MASK_TYPES, SELECTION_MAP_TYPES,
  } from './lib/masks.js';
  import { findMask } from './lib/mask-tree.js';
  import { radialAxes } from './lib/mask-geometry.js';
  import { follower } from './lib/follower.js';
  import { maskSelectionMap } from '../../features/manual-edit/api.js';
  import {
    previewContentRect,
    previewDimensions,
    previewGeometryChanged,
  } from './lib/preview-geometry.js';

  let { image } = $props();
  let root = $state(null);
  let canvas = $state(null);

  const masksSlice = selectReadable((state) => state?.adjustments?.masks);
  const photoPath = selectReadable((state) => state?.photoPath);
  const width = selectReadable((state) => state?.width);
  const height = selectReadable((state) => state?.height);
  const hasEdit = selectReadable((state) => !!state?.adjustments);
  const active = $derived(findMask($masksSlice ?? [], maskUiState.activeId));
  const type = $derived(maskType(active));
  // A Point Color range view, frame-wide or of the active mask, replaces the
  // mask tint.
  const range = $derived.by(() => {
    const view = maskUiState.pointColorRange;
    return view && (view.global || view.maskId === maskUiState.activeId) ? view : null;
  });
  // A region under the pointer in the mask bar previews over everything.
  const hover = $derived(maskUiState.hoverPreview);
  const visible = $derived(
    $hasEdit &&
      (!!hover || !!range ||
        ((maskUiState.overlay || maskUiState.overlayHold) && !!active && OVERLAY_MASK_TYPES.has(type))),
  );

  // Keyed by selection, not by mask object: a local adjustment replaces the
  // object but not the raster.
  const overlayKey = $derived(maskOverlaySignature(active, $photoPath, $width, $height));

  // Range, depth and group selections come from the render, on the source
  // the selection reads; the request follows the mask and that source.
  let selection = $state(null);
  const wantSelection = follower(
    ({ maskId: wanted, state }) => maskSelectionMap(wanted, state),
    (value, job, latest) => {
      if (latest) selection = value ? { maskId: job.input.maskId, ...value } : null;
    },
  );
  // Read only while a selection is drawn: the key is built from the whole
  // edit, which moves on every notify.
  const source = selectReadable((state) => state);
  const selectionKey = $derived(
    visible && !range && SELECTION_MAP_TYPES.has(type)
      ? JSON.stringify([
        $photoPath, { ...($source?.adjustments ?? {}), masks: null }, $source?.lrSeamV1,
        $source?.cropTool,
        // The selection, not the sliders inside it.
        JSON.stringify(active, (key, value) => (key === 'adjustments' ? value?.selection_refinement : value)),
      ])
      : '',
  );
  $effect(() => {
    const key = selectionKey;
    if (!key) {
      wantSelection('');
      selection = null;
      return;
    }
    wantSelection(key, { maskId: maskId(active), state: manualEdit.getState() });
  });

  $effect(() => {
    const key = overlayKey;
    const preview = maskUiState.semanticPreview;
    const hovered = hover;
    const show = visible;
    const drawn = selection;
    key;
    range;
    maskUiState.overlayColor;
    if (!canvas || !root || !image || !show) {
      clearCanvas();
      return;
    }
    const mask = findMask(manualEdit.getState()?.adjustments?.masks ?? [], maskUiState.activeId);
    const source = hovered ? tintedSource(hovered.width, hovered.height, hovered.weights)
      : range ? rangeSource(range) : buildSource(mask, preview, manualEdit.getState(), drawn);
    if (!source) {
      clearCanvas();
      return;
    }
    let frame = 0;
    let previous = null;
    const tick = () => {
      const content = previewContentRect(image, root);
      if (content && previewGeometryChanged(previous, content)) {
        draw(source, content);
        previous = content;
      }
      frame = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(frame);
  });

  function buildSource(mask, semanticPreview, state, drawn) {
    const currentType = maskType(mask);
    if (SELECTION_MAP_TYPES.has(currentType)) {
      return drawn?.maskId === maskId(mask) ? tintedSource(drawn.width, drawn.height, drawn.weights) : null;
    }
    if (currentType === 'Radial' || currentType === 'Linear') {
      const width = image?.naturalWidth || state?.width || 1;
      const height = image?.naturalHeight || state?.height || 1;
      const dimensions = previewDimensions(width, height, 512);
      const weights = currentType === 'Radial'
        ? radialWeights(dimensions.width, dimensions.height, maskData(mask))
        : linearWeights(dimensions.width, dimensions.height, maskData(mask));
      return tintedSource(dimensions.width, dimensions.height, weights);
    }
    if (
      semanticPreview?.weights &&
      semanticPreview.width > 0 &&
      semanticPreview.height > 0 &&
      maskId(mask) === maskUiState.activeId
    ) {
      return tintedSource(semanticPreview.width, semanticPreview.height, semanticPreview.weights);
    }
    return null;
  }

  function tintedSource(width, height, weights) {
    const source = document.createElement('canvas');
    source.width = width;
    source.height = height;
    const context = source.getContext('2d');
    const pixels = context.createImageData(width, height);
    for (let index = 0; index < weights.length; index += 1) {
      const offset = index * 4;
      pixels.data[offset] = 255;
      pixels.data[offset + 1] = 255;
      pixels.data[offset + 2] = 255;
      pixels.data[offset + 3] = Math.round(weights[index] * OVERLAY_OPACITY);
    }
    context.putImageData(pixels, 0, 0);
    context.globalCompositeOperation = 'source-in';
    context.fillStyle = getComputedStyle(root).getPropertyValue(`--${maskUiState.overlayColor}`).trim();
    context.fillRect(0, 0, width, height);
    return source;
  }

  // What the sample takes keeps the photo; the rest turns to its own
  // lightness, so the selection reads in colour against a grey frame.
  function rangeSource({ width, height, weights, lightness }) {
    const source = document.createElement('canvas');
    source.width = width;
    source.height = height;
    const context = source.getContext('2d');
    const pixels = context.createImageData(width, height);
    for (let index = 0; index < weights.length; index += 1) {
      const offset = index * 4;
      const grey = lightness[index];
      pixels.data[offset] = grey;
      pixels.data[offset + 1] = grey;
      pixels.data[offset + 2] = grey;
      pixels.data[offset + 3] = Math.round((255 - weights[index]) * 0.92);
    }
    context.putImageData(pixels, 0, 0);
    return source;
  }

  // The render's geometry (`operators/masks_geometry.rs`) on the displayed
  // frame: semi-axes and the fade band in per-axis fractions of it.
  function radialWeights(width, height, mask) {
    const weights = new Uint8Array(width * height);
    const centerX = mask.center_x * width;
    const centerY = mask.center_y * height;
    const axes = radialAxes(mask, { width, height });
    const rx = Math.max(1, axes.x);
    const ry = Math.max(1, axes.y);
    const inner = 1 - clamp(mask.feather, 0, 1);
    // Turned by its angle, clockwise on screen, as the render turns it.
    const radians = Number(mask.angle ?? 0) * Math.PI / 180;
    const [cos, sin] = [Math.cos(radians), Math.sin(radians)];
    for (let y = 0; y < height; y += 1) {
      for (let x = 0; x < width; x += 1) {
        const [ox, oy] = [x - centerX, y - centerY];
        const reach = Math.hypot((ox * cos + oy * sin) / rx, (oy * cos - ox * sin) / ry);
        let weight = reach <= inner ? 1 : reach >= 1 ? 0 : 1 - smooth((reach - inner) / Math.max(0.001, 1 - inner));
        if (mask.invert) weight = 1 - weight;
        weights[y * width + x] = Math.round(weight * 255);
      }
    }
    return weights;
  }

  function linearWeights(width, height, mask) {
    const weights = new Uint8Array(width * height);
    const startX = mask.start_x * width;
    const startY = mask.start_y * height;
    let dx = mask.end_x * width - startX;
    let dy = mask.end_y * height - startY;
    const length = Math.max(1, Math.sqrt(dx * dx + dy * dy));
    dx /= length;
    dy /= length;
    const fraction = Math.hypot(mask.end_x - mask.start_x, mask.end_y - mask.start_y);
    const share = clamp(mask.width, 0.05, 1);
    const band = Math.max(1, fraction > 1e-6 ? share * length / fraction : share * Math.min(width, height));
    for (let y = 0; y < height; y += 1) {
      for (let x = 0; x < width; x += 1) {
        const amount = clamp(((x - startX) * dx + (y - startY) * dy) / band, 0, 1);
        let weight = 1 - smooth(amount);
        if (mask.invert) weight = 1 - weight;
        weights[y * width + x] = Math.round(weight * 255);
      }
    }
    return weights;
  }

  function draw(source, content) {
    const ratio = window.devicePixelRatio || 1;
    const width = Math.max(1, Math.round(root.clientWidth * ratio));
    const height = Math.max(1, Math.round(root.clientHeight * ratio));
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    const context = canvas.getContext('2d');
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    context.clearRect(0, 0, root.clientWidth, root.clientHeight);
    context.drawImage(source, content.x, content.y, content.width, content.height);
  }

  function clearCanvas() {
    if (!canvas) return;
    canvas.getContext('2d').clearRect(0, 0, canvas.width, canvas.height);
  }

  function smooth(value) {
    return value * value * (3 - 2 * value);
  }

</script>

<div class="mask-overlay" bind:this={root} class:visible>
  <canvas bind:this={canvas}></canvas>
</div>

<style>
  .mask-overlay {
    position: absolute;
    inset: 0;
    overflow: hidden;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--dur-fast) var(--ease-out);
  }
  .mask-overlay.visible {
    opacity: 1;
  }
  .mask-overlay canvas {
    display: block;
    width: 100%;
    height: 100%;
  }
</style>
