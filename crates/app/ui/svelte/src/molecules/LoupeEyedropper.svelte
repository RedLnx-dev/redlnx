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
  // Eyedropper over the photo: its button, the loupe that follows the pointer,
  // and the click that samples the source under it.
  import { manualEdit, manualEditStore, photoEdit } from '../lib/store-bridge.js';
  import { mount, unmount } from 'svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import {
    previewPixelAt, loupePosition, meanPreviewRgb,
  } from '../lib/preview-geometry.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { beginViewerPick, viewerPointAt } from '../lib/viewer-pick-session.js';
  import { sampleNativeWbRoi } from '../../features/manual-edit/api.js';
  import { onPresented } from '../../features/manual-edit/renderSession.js';
  import { showToast } from '../../shared/toast.js';
  import { t } from '../lib/i18n.js';

  // `sample(x, y, state, nativeFrame)` is the backend's pick at a point;
  // `apply(request)` runs it on the open develop and writes what it found.
  // `verdict`, when the pick can refuse a spot, rings the loupe on hover:
  // `issue(rgba, width, left, top)` rejects a display patch at once,
  // `accepts(result)` reads a dry run of `sample`.
  let {
    mode,
    labelKey,
    cropToolKey,
    unavailableKey,
    sample,
    apply,
    verdict = null,
    shortcut = null,
    disabled = false,
  } = $props();

  let picking = $state(false);
  const canPick = $derived(!disabled && !!photoEdit.adjustments && !photoEdit.loading);
  const photoPath = $derived(photoEdit.photoPath);
  const adjustments = $derived($manualEditStore?.adjustments);
  const loading = $derived(photoEdit.loading);
  const lrSeamV1 = $derived(photoEdit.lrSeamV1);
  const renderRevision = $derived(photoEdit.renderRevision);
  let activation = null;

  function togglePicking() {
    if (!picking) {
      const state = manualEdit.getState();
      activation = { photoPath: state.photoPath, adjustments: state.adjustments,
        lrSeamV1: state.lrSeamV1, renderRevision: state.renderRevision };
    }
    picking = !picking;
  }

  $effect(() => shortcut ? registerShortcutHandler(shortcut, {
    enabled: () => canPick,
    run: togglePicking,
  }) : undefined);

  const GRID = 15;
  const CELL = 8;
  const LOUPE = GRID * CELL;
  const SVG_NS = 'http://www.w3.org/2000/svg';
  // Gap between the pointer and the loupe box; the lens sits right beside it.
  const LOUPE_GAP = 8;
  const CHECK_PATH = 'M3.5 8.5 6.5 11.5 12.5 4.5';
  const CROSS_PATH = 'M4.5 4.5 11.5 11.5M11.5 4.5 4.5 11.5';

  // The backend inverts the full render geometry from display fractions; the
  // crop editor's uncropped canvas falls outside that inverse.
  function unsupportedGeometry(state) {
    return state.cropTool ? t(cropToolKey) : null;
  }

  function createLoupe() {
    const root = document.createElement('div');
    root.className = 'pick-loupe';
    root.setAttribute('role', 'status');
    const canvas = document.createElement('canvas');
    canvas.width = LOUPE;
    canvas.height = LOUPE;
    canvas.className = 'pick-loupe-canvas';
    const lens = document.createElement('div');
    lens.className = 'pick-loupe-lens';
    const busy = document.createElement('div');
    busy.className = 'pick-loupe-busy';
    lens.append(canvas, busy);
    const spinner = mount(Spinner, { target: busy, props: { size: '1.6rem' } });
    const badge = document.createElementNS(SVG_NS, 'svg');
    badge.setAttribute('class', 'pick-loupe-verdict');
    badge.setAttribute('viewBox', '0 0 16 16');
    badge.setAttribute('aria-hidden', 'true');
    const mark = document.createElementNS(SVG_NS, 'path');
    badge.append(mark);
    const rgb = document.createElement('div');
    rgb.className = 'pick-loupe-rgb';
    root.append(badge, lens, rgb);
    document.body.append(root);
    return { root, canvas, rgb, badge, mark, spinner };
  }

  // Whether the spot under the lens can be picked; null while nobody knows.
  function showVerdict(loupe, accepted) {
    const state = accepted === null ? 'unknown' : accepted ? 'accepted' : 'refused';
    loupe.badge.dataset.state = state;
    loupe.root.dataset.verdict = state;
    loupe.mark.setAttribute('d', accepted === null ? '' : accepted ? CHECK_PATH : CROSS_PATH);
  }

  function rgbText(mean) {
    return mean
      ? t('manualEdit.basic.wb.loupeRgbValues', { r: mean[0], g: mean[1], b: mean[2] })
      : t('manualEdit.basic.wb.loupeRgbValues', { r: '-', g: '-', b: '-' });
  }
  async function pickAt(point, native) {
    try {
      await apply(async (snapshot) => {
        if (snapshot.renderRevision !== activation?.renderRevision) return {};
        if (!native) {
          const result = await sample(point.x, point.y, snapshot);
          return manualEdit.getState().renderRevision === snapshot.renderRevision ? result : {};
        }
        // Click takes its own ROI: a hover result may belong to an earlier
        // refinement, photo, pointer, or revision. The backend validates the
        // resulting frame key before and after its source-base lookup.
        const roi = await sampleNativeWbRoi(point.x, point.y, snapshot.photoPath);
        if (!roi || roi.rgba?.length !== GRID * GRID * 4 ||
            manualEdit.getState().renderRevision !== snapshot.renderRevision) return {};
        const result = await sample(point.x, point.y, snapshot, roi);
        return manualEdit.getState().renderRevision === snapshot.renderRevision ? result : {};
      });
    } catch (err) {
      showToast(String(err), 'error');
    }
  }

  $effect(() => {
    if (!picking) return;
    if (!adjustments || loading || !activation ||
        photoPath !== activation.photoPath || adjustments !== activation.adjustments ||
        lrSeamV1 !== activation.lrSeamV1 || renderRevision !== activation.renderRevision) {
      picking = false;
      return;
    }
    const image = document.getElementById('me-svelte-preview-image');
    if (!image || image.classList.contains('hidden')) {
      picking = false;
      return;
    }
    const loupe = createLoupe();
    showVerdict(loupe, null);
    const ctx = loupe.canvas.getContext('2d', { willReadFrequently: true });
    const probe = document.createElement('canvas');
    probe.width = probe.height = 5;
    const probeCtx = probe.getContext('2d', { willReadFrequently: true });
    let frame = 0;
    let pending = null;
    let valid = false;
    let disposed = false;
    let nativeBusy = false;
    let nativeWanted = null;
    let nativeSerial = 0;
    // Last pointer position: zoom, pan and refinement change what lies under
    // a still pointer, so every presented frame re-reads it.
    let pointer = null;
    let hasPixels = false;
    const nativeCanvas = document.createElement('canvas');
    nativeCanvas.width = nativeCanvas.height = GRID;
    const nativeCtx = nativeCanvas.getContext('2d');
    const setBusy = (busy) => { loupe.root.dataset.busy = busy ? 'true' : 'false'; };
    setBusy(false);
    // Hover verdict: a patch without an issue, confirmed by a dry run of the
    // same sample the click takes; one request in flight, latest wins.
    let verdictSerial = 0;
    let verdictBusy = false;
    let verdictWanted = null;
    const judge = async (point, frameKey) => {
      if (verdictBusy) { verdictWanted = { point, frameKey, serial: verdictSerial }; return; }
      const serial = verdictSerial;
      verdictBusy = true;
      let accepted = false;
      try {
        const state = manualEdit.getState();
        accepted = matchesActivation(state) &&
          verdict.accepts(await sample(point.x, point.y, state, frameKey));
      } catch {
        accepted = false;
      } finally {
        verdictBusy = false;
      }
      if (disposed) return;
      if (serial === verdictSerial) showVerdict(loupe, accepted);
      const next = verdictWanted;
      verdictWanted = null;
      if (next && next.serial === verdictSerial) void judge(next.point, next.frameKey);
    };
    const assess = (point, rgba, width, offset, frameKey) => {
      if (!verdict) return;
      verdictSerial++;
      verdictWanted = null;
      if (verdict.issue(rgba, width, offset, offset)) showVerdict(loupe, false);
      else void judge(point, frameKey);
    };
    const unjudged = () => {
      verdictSerial++;
      verdictWanted = null;
      showVerdict(loupe, null);
    };
    const hide = () => {
      unjudged();
      nativeSerial++;
      nativeWanted = null;
      pointer = null;
      valid = false;
      setBusy(false);
      loupe.root.style.display = 'none';
    };
    const nativePresented = () => document.body.classList.contains('native-preview-presented');
    const rasterAvailable = () =>
      !nativePresented() &&
      !(image.currentSrc || image.src).startsWith('data:image/svg+xml');
    const matchesActivation = (state) =>
      state.photoPath === activation.photoPath &&
      state.adjustments === activation.adjustments && !state.loading &&
      state.renderRevision === activation.renderRevision;
    const markSample = () => {
      const colors = getComputedStyle(loupe.root);
      const edge = (GRID - 5) / 2 * CELL;
      ctx.lineWidth = 1;
      ctx.strokeStyle = colors.getPropertyValue('--border-strong').trim();
      ctx.strokeRect(edge - 0.5, edge - 0.5, 5 * CELL + 1, 5 * CELL + 1);
      ctx.strokeStyle = colors.getPropertyValue('--text-bright').trim();
      ctx.strokeRect(edge + 0.5, edge + 0.5, 5 * CELL - 1, 5 * CELL - 1);
      ctx.strokeRect(Math.floor(GRID / 2) * CELL + 0.5, Math.floor(GRID / 2) * CELL + 0.5,
        CELL - 1, CELL - 1);
    };
    const place = (point) => {
      loupe.root.style.display = 'flex';
      const pos = loupePosition(point, loupe.root.offsetWidth, loupe.root.offsetHeight,
        innerWidth, innerHeight, LOUPE_GAP);
      loupe.root.style.left = `${pos.x}px`;
      loupe.root.style.top = `${pos.y}px`;
    };
    // Nothing trustworthy under the pointer: an empty lens, no values.
    const blank = (point, note = null) => {
      valid = false;
      hasPixels = false;
      unjudged();
      setBusy(false);
      ctx?.clearRect(0, 0, LOUPE, LOUPE);
      loupe.rgb.textContent = note || rgbText(null);
      place(point);
    };
    const nativeRequest = async (point, serial) => {
      if (nativeBusy) { nativeWanted = { point, serial }; return; }
      nativeBusy = true;
      // The first readback can wait for the display pipeline to warm up.
      if (!hasPixels) setBusy(true);
      try {
        const roi = await sampleNativeWbRoi(point.x, point.y, activation.photoPath);
        const state = manualEdit.getState();
        // A newer pointer or frame owns the lens; its own request follows.
        if (disposed || serial !== nativeSerial || !nativePresented() ||
            !matchesActivation(state)) return;
        if (!ctx || !nativeCtx || roi?.rgba?.length !== GRID * GRID * 4 ||
            unsupportedGeometry(state)) throw new Error('native patch unavailable');
        nativeCtx.putImageData(new ImageData(Uint8ClampedArray.from(roi.rgba), GRID, GRID), 0, 0);
        ctx.clearRect(0, 0, LOUPE, LOUPE);
        ctx.imageSmoothingEnabled = false;
        ctx.drawImage(nativeCanvas, 0, 0, LOUPE, LOUPE);
        markSample();
        loupe.rgb.textContent = rgbText(meanPreviewRgb(roi.rgba, GRID, 5, 5));
        place(point);
        hasPixels = true;
        valid = true;
        setBusy(false);
        assess(point, roi.rgba, GRID, 5, roi);
      } catch {
        if (!disposed && serial === nativeSerial) blank(point);
      } finally {
        nativeBusy = false;
        const next = nativeWanted;
        nativeWanted = null;
        if (!disposed && next && next.serial === nativeSerial) {
          void nativeRequest(next.point, next.serial);
        }
      }
    };
    const draw = () => {
      frame = 0;
      const point = pending;
      pending = null;
      if (!point) return;
      const state = manualEdit.getState();
      if (nativePresented()) {
        const serial = ++nativeSerial;
        const unsupported = unsupportedGeometry(state);
        if (!ctx || unsupported || !matchesActivation(state)) {
          blank(point, unsupported);
          return;
        }
        // One readback in flight, latest pointer wins; no full-frame transfer.
        // The lens keeps its last pixels until the new patch lands.
        valid = false;
        place(point);
        void nativeRequest(point, serial);
        return;
      }
      nativeSerial++;
      if (!rasterAvailable()) {
        blank(point);
        return;
      }
      const pixel = previewPixelAt(point, image);
      if (!pixel || !matchesActivation(state) || image.classList.contains('hidden') ||
          !ctx || !probeCtx) {
        hide();
        return;
      }
      const unsupported = unsupportedGeometry(state);
      const inside = pixel.x >= 2 && pixel.y >= 2 &&
        pixel.x < image.naturalWidth - 2 && pixel.y < image.naturalHeight - 2;
      ctx.clearRect(0, 0, LOUPE, LOUPE);
      ctx.imageSmoothingEnabled = false;
      const left = pixel.x - Math.floor(GRID / 2);
      const top = pixel.y - Math.floor(GRID / 2);
      const sx = Math.max(0, left);
      const sy = Math.max(0, top);
      const ex = Math.min(image.naturalWidth, left + GRID);
      const ey = Math.min(image.naturalHeight, top + GRID);
      let patch = null;
      try {
        if (ex > sx && ey > sy) ctx.drawImage(image, sx, sy, ex - sx, ey - sy,
          (sx - left) * CELL, (sy - top) * CELL, (ex - sx) * CELL, (ey - sy) * CELL);
        if (inside) {
          probeCtx.clearRect(0, 0, 5, 5);
          probeCtx.drawImage(image, pixel.x - 2, pixel.y - 2, 5, 5, 0, 0, 5, 5);
          patch = probeCtx.getImageData(0, 0, 5, 5).data;
        }
      } catch {
        blank(point);
        return;
      }
      valid = !unsupported && inside;
      hasPixels = true;
      setBusy(false);
      loupe.rgb.textContent = unsupported || rgbText(patch && meanPreviewRgb(patch, 5, 0, 0));
      if (valid) assess(point, patch, 5, 0, null);
      else unjudged();
      place(point);
      // The square is the display 5×5; the sample reads its own linear 5×5
      // patch of the base at the same displayed position.
      markSample();
    };
    const request = (point) => {
      pending = point;
      if (!frame) frame = requestAnimationFrame(draw);
    };
    const offPresented = onPresented(() => {
      if (disposed || !pointer || loupe.root.style.display === 'none') return;
      const point = viewerPointAt(pointer, image);
      if (point) request(point);
    });
    const cancel = beginViewerPick({
      mode,
      onMove: (point) => {
        if (!point) {
          hide();
          return;
        }
        pointer = { clientX: point.clientX, clientY: point.clientY };
        request(point);
      },
      onLeave: hide,
      onCommit: (point) => {
        if (frame) cancelAnimationFrame(frame);
        frame = 0;
        const native = nativePresented();
        if (!native) {
          pending = point;
          draw();
        }
        const state = manualEdit.getState();
        const match = matchesActivation(state) && state.lrSeamV1 === activation.lrSeamV1;
        const pixel = previewPixelAt(point, image);
        const safe = native ? !!point : pixel && pixel.x >= 2 && pixel.y >= 2 &&
          pixel.x < image.naturalWidth - 2 && pixel.y < image.naturalHeight - 2;
        picking = false;
        if (match && safe && (native || valid) && !unsupportedGeometry(state) &&
            (native || rasterAvailable())) void pickAt(point, native);
        else if (match) showToast(unsupportedGeometry(state) ||
          t(unavailableKey), 'error');
      },
      onCancel: () => (picking = false),
    });
    return () => {
      disposed = true;
      nativeSerial++;
      nativeWanted = null;
      verdictSerial++;
      offPresented();
      cancel();
      if (frame) cancelAnimationFrame(frame);
      unmount(loupe.spinner);
      loupe.root.remove();
    };
  });
</script>

<button
  class="loupe-picker"
  class:active={picking}
  type="button"
  disabled={!canPick}
  aria-pressed={picking}
  aria-label={t(labelKey)}
  onclick={togglePicking}
>
  <svg viewBox="0 0 16 16" aria-hidden="true">
    <circle cx="8" cy="8" r="4.6" />
    <path d="M8 1.5v2.2M8 12.3v2.2M1.5 8h2.2M12.3 8h2.2" />
    <circle cx="8" cy="8" r="1" fill="currentColor" stroke="none" />
  </svg>
</button>

<style>
  .loupe-picker {
    display: grid;
    place-items: center;
    width: var(--space-xl);
    height: var(--space-xl);
    padding: 0;
    color: var(--text-bright);
    background: transparent;
    border: 1px solid var(--border-light);
    border-radius: 50%;
    cursor: pointer;
    transition: color var(--dur-fast) var(--ease-hover), border-color var(--dur-fast) var(--ease-hover);
  }
  .loupe-picker:hover, .loupe-picker:focus-visible, .loupe-picker.active {
    color: var(--primary);
    border-color: var(--primary);
  }
  .loupe-picker:disabled { color: var(--text-muted); cursor: not-allowed; opacity: 0.55; }
  .loupe-picker svg {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  :global(.manual-edit-preview-image.viewer-picking) { cursor: crosshair; }
  :global(.pick-loupe) {
    --pick-loupe-ring: var(--primary);
    position: fixed;
    z-index: 10000;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-xs);
    pointer-events: none;
  }
  :global(.pick-loupe[data-verdict='accepted']) { --pick-loupe-ring: var(--success); }
  :global(.pick-loupe-lens) {
    position: relative;
    padding: var(--space-3xs);
    background: linear-gradient(135deg, var(--pick-loupe-ring), transparent);
    border-radius: 50%;
    transition: background var(--dur-fast) var(--ease-hover);
  }
  :global(.pick-loupe-canvas) {
    display: block;
    width: 120px;
    height: 120px;
    image-rendering: pixelated;
    background: var(--bg-input);
    border-radius: 50%;
  }
  :global(.pick-loupe-busy) {
    position: absolute;
    inset: 0;
    display: none;
    place-items: center;
  }
  :global(.pick-loupe[data-busy='true'] .pick-loupe-busy) { display: grid; }
  :global(.pick-loupe-verdict) {
    position: absolute;
    top: 0;
    left: 50%;
    z-index: 1;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: var(--space-3xs);
    fill: none;
    stroke-width: 2.2;
    stroke-linecap: round;
    stroke-linejoin: round;
    background: var(--bg-elevated);
    border: 1px solid var(--border-light);
    border-radius: 50%;
    transform: translate(-50%, -50%);
  }
  :global(.pick-loupe-verdict[data-state='accepted']) { stroke: var(--success); border-color: var(--success-border); }
  :global(.pick-loupe-verdict[data-state='refused']) { stroke: var(--error); border-color: var(--error-border); }
  :global(.pick-loupe-verdict[data-state='unknown']) { visibility: hidden; }
  :global(.pick-loupe-rgb) {
    padding: 0 var(--space-xs);
    color: var(--text-bright);
    background: var(--bg-elevated);
    border-radius: var(--radius);
    font: var(--fs-xs) var(--mono);
    font-variant-numeric: tabular-nums;
    white-space: pre;
  }
</style>
