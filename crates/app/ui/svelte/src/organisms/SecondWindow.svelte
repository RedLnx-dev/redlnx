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
  // The photo in focus in the main window, or a photo locked here for
  // comparison. Supports 100% real-pixel zoom and pan, live Develop crop and
  // before/after fidelity, Tauri event sync (`emitTo`), and single-flight
  // frame backpressure so slower webview decoders never queue frames.
  import { tauriApi } from '../../core/tauri.js';
  import { setLanguage } from '../../i18n/index.js';
  import { ICONS } from '../../icons.js';
  import { basename } from '../../shared/path.js';
  import { forgetStoredPreviews } from '../../shared/previews.js';
  import GradingGlyph from '../atoms/GradingGlyph.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import ContextMenu from '../molecules/ContextMenu.svelte';
  import { closeContextMenu, contextMenu, openContextMenu } from '../lib/context-menu.svelte.js';
  import {
    invoke,
    isMissingAsset,
    libraryAssetDetails,
    libraryPreviewFull,
    libraryPreviewLarge,
    libraryThumbnail,
    listen,
    t,
  } from '../lib/library-bridge.js';
  import { wheelZoom } from '../lib/wheel-zoom.js';

  const TO_SECOND = 'second-window://to-second';
  const TO_MAIN = 'second-window://to-main';
  const MOVING_SIDE = 1600;
  const MOVING_INTERVAL_MS = 250;
  const SETTLE_MS = 350;
  const CAPTION_MS = 2800;
  const DRAG_THRESHOLD = 4;
  // Mirrors GRADING_COLORS in library-grading.js without pulling Library stores
  // into the standalone second-window bundle.
  const COLOR_TOKENS = [
    'var(--text-muted)',
    'var(--slider-swatch-red)',
    'var(--accent-yellow)',
    'var(--success)',
    'var(--accent-blue)',
    'var(--accent-purple)',
  ];
  const colorToken = (value) => COLOR_TOKENS[Number(value) || 0] ?? COLOR_TOKENS[0];

  // Apply persisted language immediately so first paint matches the user's locale.
  try {
    const stored = JSON.parse(localStorage.getItem('redlnx.settings.v1') || 'null');
    if (stored?.language) setLanguage(stored.language);
  } catch {
    void 0;
  }

  let photo = $state.raw(null);
  let latestPhoto = $state.raw(null);
  let locked = $state(false);
  let emptyReason = $state('empty'); // 'empty' | 'removed' | 'unavailable'

  let fitSrc = $state('');
  let detailSrc = $state('');
  let detailPart = $state.raw([0, 0, 1, 1]);
  let uncroppedCrop = $state.raw(null);

  let fitSize = $state.raw([0, 0]);
  let nativeSize = $state.raw([0, 0]);
  let viewport = $state.raw({ width: window.innerWidth || 1280, height: window.innerHeight || 720 });
  let zoom = $state(1);
  let panX = $state(0);
  let panY = $state(0);
  let dragging = $state(false);
  let fullscreen = $state(false);
  let captionShown = $state(false);
  let barHover = $state(false);

  let developView = $state.raw({ path: null, before: false, beforeRev: 0, cropTool: false, crop: null });

  const appWindow = tauriApi?.window?.getCurrentWindow?.();
  const samePhoto = (one, other) =>
    Boolean(one && other) &&
    one.path === other.path &&
    one.assetId === other.assetId &&
    one.variantId === other.variantId;
  const usesFileForZoom = (item) => Boolean(item?.assetId && !item.developed && !item.variantId);
  const dpr = () => Math.max(1, window.devicePixelRatio || 1);
  const fullSide = () => Math.ceil(Math.max(viewport.width, viewport.height) * dpr());
  const isLiveDevelop = () =>
    Boolean(photo?.develop) && (!locked || samePhoto(photo, latestPhoto));
  const activeDevelopCrop = () =>
    isLiveDevelop() && developView.path === photo?.path && developView.cropTool ? developView.crop : null;
  const activeBefore = () =>
    isLiveDevelop() && developView.path === photo?.path && developView.before;

  // Geometry of the fitted photo inside the stage, in CSS pixels. Uses the
  // decoded preview dimensions in Library so cropped renditions never stretch
  // to uncropped sensor metadata, and `nativeSize` in live Develop.
  const photoAspect = $derived.by(() => {
    const [nw, nh] = nativeSize;
    const [fw, fh] = fitSize;
    if (isLiveDevelop() && nw > 0 && nh > 0) {
      if (uncroppedCrop) {
        const cw = nw * (uncroppedCrop.right - uncroppedCrop.left);
        const ch = nh * (uncroppedCrop.bottom - uncroppedCrop.top);
        if (cw > 0 && ch > 0) return cw / ch;
      }
      return nw / nh;
    }
    if (fw > 0 && fh > 0) return fw / fh;
    if (nw > 0 && nh > 0) return nw / nh;
    if (photo?.width > 0 && photo?.height > 0) return photo.width / photo.height;
    return viewport.width / Math.max(1, viewport.height);
  });

  const fitBox = $derived.by(() => {
    const w = Math.max(1, viewport.width);
    const h = Math.max(1, viewport.height);
    const aspect = photoAspect;
    if (w / h > aspect) return { width: h * aspect, height: h };
    return { width: w, height: w / aspect };
  });

  // Zoom factor where 1 native photo pixel maps to 1 physical screen pixel.
  function oneToOneZoom() {
    const [nw, nh] = nativeSize;
    const baseW = nw > 0 ? nw : (photo?.width || 0);
    const baseH = nh > 0 ? nh : (photo?.height || 0);
    if (baseW <= 0 || baseH <= 0) return 2;
    const scale = dpr();
    const effW = uncroppedCrop ? baseW * (uncroppedCrop.right - uncroppedCrop.left) : baseW;
    const effH = uncroppedCrop ? baseH * (uncroppedCrop.bottom - uncroppedCrop.top) : baseH;
    const physFitW = fitBox.width * scale;
    const physFitH = fitBox.height * scale;
    const ratio = Math.max(effW / Math.max(1, physFitW), effH / Math.max(1, physFitH));
    // If the image already fits at >= 100%, still give a useful 2x loupe click.
    return ratio > 1.08 ? ratio : 2;
  }

  function clampPan(nextPanX, nextPanY, nextZoom) {
    if (nextZoom <= 1.001) return { x: 0, y: 0 };
    const maxX = Math.max(0, (fitBox.width * nextZoom - viewport.width) / 2);
    const maxY = Math.max(0, (fitBox.height * nextZoom - viewport.height) / 2);
    return {
      x: Math.max(-maxX, Math.min(maxX, nextPanX)),
      y: Math.max(-maxY, Math.min(maxY, nextPanY)),
    };
  }

  const photoRect = $derived.by(() => {
    const width = fitBox.width * zoom;
    const height = fitBox.height * zoom;
    const left = (viewport.width - width) / 2 + panX;
    const top = (viewport.height - height) / 2 + panY;
    return { left, top, width, height };
  });

  const detailStyle = $derived.by(() => {
    const [l, tFrac, r, b] = detailPart;
    const left = photoRect.left + l * photoRect.width;
    const top = photoRect.top + tFrac * photoRect.height;
    const width = Math.max(1, (r - l) * photoRect.width);
    const height = Math.max(1, (b - tFrac) * photoRect.height);
    return { left, top, width, height };
  });

  // Fallback crop transform for the compressed develop route during live Crop tool.
  const fitImageRect = $derived.by(() => {
    if (!uncroppedCrop) return photoRect;
    const cw = Math.max(1e-4, uncroppedCrop.right - uncroppedCrop.left);
    const ch = Math.max(1e-4, uncroppedCrop.bottom - uncroppedCrop.top);
    return {
      left: photoRect.left - (uncroppedCrop.left / cw) * photoRect.width,
      top: photoRect.top - (uncroppedCrop.top / ch) * photoRect.height,
      width: photoRect.width / cw,
      height: photoRect.height / ch,
    };
  });

  const zoomPercent = $derived.by(() => {
    if (zoom <= 1.001) return 0;
    const target = oneToOneZoom();
    return Math.max(1, Math.round((zoom / target) * 100));
  });

  const captionVisible = $derived(captionShown || barHover || zoom > 1.001);

  // Owned blob URLs so every replaced frame is revoked once painted or dropped.
  let pictureOrder = 0;
  let ownedFitBlob = '';
  let ownedDetailBlob = '';
  let frameInFlight = false;
  let pendingPull = null;
  let lastFrameDoneAt = 0;
  let movingTimer = 0;
  let settleTimer = 0;
  let captionTimer = 0;
  let fullZoomToken = 0;

  function sendToMain(payload) {
    void tauriApi?.event?.emitTo?.('main', TO_MAIN, payload)?.catch(() => {});
  }

  function revokeFitBlob() {
    if (!ownedFitBlob) return;
    URL.revokeObjectURL(ownedFitBlob);
    ownedFitBlob = '';
  }

  function revokeDetailBlob() {
    if (!ownedDetailBlob) return;
    URL.revokeObjectURL(ownedDetailBlob);
    ownedDetailBlob = '';
  }

  function clearZoom(notifyBackend = true) {
    if (zoom === 1 && panX === 0 && panY === 0 && !detailSrc) return;
    zoom = 1;
    panX = 0;
    panY = 0;
    detailSrc = '';
    detailPart = [0, 0, 1, 1];
    revokeDetailBlob();
    if (notifyBackend && isLiveDevelop()) requestFrame(true);
  }

  // Wait for image load (plus off-thread decode when the compositor resolves it
  // promptly) so swapping `src` avoids blank flashes without ever wedging
  // single-flight backpressure if a software compositor stalls `decode()`.
  function decodeImage(url) {
    return new Promise((resolve) => {
      const probe = new Image();
      let settled = false;
      const done = () => {
        if (settled) return;
        settled = true;
        resolve({ width: probe.naturalWidth || 0, height: probe.naturalHeight || 0 });
      };
      probe.onload = () => {
        if (typeof probe.decode !== 'function') {
          done();
          return;
        }
        const guard = setTimeout(done, 150);
        probe.decode().then(
          () => {
            clearTimeout(guard);
            done();
          },
          () => {
            clearTimeout(guard);
            done();
          },
        );
      };
      probe.onerror = done;
      probe.src = url;
    });
  }

  function nextPaint() {
    return new Promise((resolve) => requestAnimationFrame(() => resolve()));
  }

  function parseFramePacket(buffer) {
    if (!(buffer instanceof ArrayBuffer) || buffer.byteLength < 5) return null;
    const view = new DataView(buffer);
    const headerLen = view.getUint32(0, true);
    if (4 + headerLen >= buffer.byteLength) return null;
    const meta = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 4, headerLen)));
    const jpeg = new Uint8Array(buffer, 4 + headerLen);
    return { meta, jpeg };
  }

  function orientedTargetSize(target, dims) {
    if (!usesFileForZoom(target) || !(target.width > 0 && target.height > 0)) {
      return [dims.width, dims.height];
    }
    const sameOrientation = (target.width >= target.height) === (dims.width >= dims.height);
    return sameOrientation ? [target.width, target.height] : [target.height, target.width];
  }

  async function showStored(target, { full = false } = {}) {
    const order = ++pictureOrder;
    const current = () => order === pictureOrder;
    if (!target?.assetId) {
      fitSrc = '';
      detailSrc = '';
      fitSize = [0, 0];
      revokeFitBlob();
      revokeDetailBlob();
      emptyReason = target ? 'unavailable' : 'empty';
      return;
    }
    uncroppedCrop = null;
    detailSrc = '';
    revokeDetailBlob();
    let sharp = false;
    const small = libraryThumbnail(target.assetId, 'interactive', current, target.variantId).catch(() => null);
    const large = libraryPreviewLarge(target.assetId, 'interactive', current, target.variantId).catch(() => null);
    void small.then(async (url) => {
      if (!url || !current() || sharp) return;
      const dims = await decodeImage(url);
      if (!current() || sharp) return;
      fitSrc = url;
      revokeFitBlob();
      if (dims.width && dims.height) {
        fitSize = [dims.width, dims.height];
        if (!nativeSize[0] || !nativeSize[1]) nativeSize = orientedTargetSize(target, dims);
      }
    });
    const url = await large;
    if (url) {
      sharp = true;
      const dims = await decodeImage(url);
      if (!current()) return;
      fitSrc = url;
      revokeFitBlob();
      if (dims.width && dims.height) {
        fitSize = [dims.width, dims.height];
        nativeSize = orientedTargetSize(target, dims);
      }
      if (full && zoom > 1.001) void loadLibraryFull(target);
      return;
    }
    if (!(await small) && current()) {
      fitSrc = '';
      fitSize = [0, 0];
      revokeFitBlob();
      emptyReason = 'unavailable';
    }
  }

  async function loadLibraryFull(target) {
    if (!usesFileForZoom(target)) return;
    const token = ++fullZoomToken;
    const url = await libraryPreviewFull(target.assetId, target.path).catch(() => null);
    if (!url || token !== fullZoomToken || !samePhoto(photo, target) || zoom <= 1.001) return;
    const dims = await decodeImage(url);
    if (token !== fullZoomToken || !samePhoto(photo, target) || zoom <= 1.001) return;
    fitSrc = url;
    revokeFitBlob();
    if (dims.width && dims.height) {
      fitSize = [dims.width, dims.height];
      nativeSize = [dims.width, dims.height];
    }
  }

  // Single-flight develop frame pull with latest-wins pending slot: drops
  // intermediate frames whenever decode + paint takes longer than 250 ms.
  function requestFrame(full = false) {
    if (!isLiveDevelop() || document.hidden) return;
    pendingPull = { full: Boolean(pendingPull?.full || full) };
    void pumpFrame();
  }

  function scheduleSettle() {
    clearTimeout(settleTimer);
    settleTimer = setTimeout(() => {
      if (isLiveDevelop() && !document.hidden) requestFrame(true);
    }, SETTLE_MS);
  }

  async function pumpFrame() {
    if (frameInFlight || !pendingPull) return;
    if (!pendingPull.full) {
      const wait = MOVING_INTERVAL_MS - (performance.now() - lastFrameDoneAt);
      if (wait > 0) {
        clearTimeout(movingTimer);
        movingTimer = setTimeout(() => void pumpFrame(), wait);
        return;
      }
    }
    clearTimeout(movingTimer);
    const req = pendingPull;
    pendingPull = null;
    if (!isLiveDevelop() || document.hidden) return;

    const targetPath = photo.path;
    const scale = dpr();
    const maxDim = req.full ? fullSide() : Math.min(MOVING_SIDE, fullSide());
    const crop = activeDevelopCrop();
    const before = activeBefore();
    const view = {
      width: Math.max(1, viewport.width * scale),
      height: Math.max(1, viewport.height * scale),
      zoom,
      panX: panX * scale,
      panY: panY * scale,
    };

    frameInFlight = true;
    try {
      const raw = await invoke('second_window_frame', {
        photoPath: targetPath,
        maxDim,
        view,
        crop,
        before,
      }).catch((error) => {
        console.warn('[second-window] frame unavailable', error);
        return null;
      });
      if (!isLiveDevelop() || photo?.path !== targetPath) return;
      const packet = parseFramePacket(raw);
      if (!packet) return;

      const { meta, jpeg } = packet;
      const url = URL.createObjectURL(new Blob([jpeg], { type: 'image/jpeg' }));
      const order = ++pictureOrder;
      const dims = await decodeImage(url);
      if (order !== pictureOrder || !isLiveDevelop() || photo?.path !== targetPath) {
        URL.revokeObjectURL(url);
        return;
      }
      const nw = Number(meta.native?.[0]) || dims.width;
      const nh = Number(meta.native?.[1]) || dims.height;
      if (nw > 0 && nh > 0) nativeSize = [nw, nh];
      const part = Array.isArray(meta.part) && meta.part.length === 4 ? meta.part : [0, 0, 1, 1];
      const isWhole = part[0] <= 1e-4 && part[1] <= 1e-4 && part[2] >= 1 - 1e-4 && part[3] >= 1 - 1e-4;
      uncroppedCrop = meta.uncropped ? crop : null;

      if (isWhole) {
        const previous = ownedFitBlob;
        ownedFitBlob = url;
        fitSrc = url;
        if (dims.width && dims.height) fitSize = [dims.width, dims.height];
        detailSrc = '';
        detailPart = [0, 0, 1, 1];
        revokeDetailBlob();
        if (previous) URL.revokeObjectURL(previous);
      } else {
        const previous = ownedDetailBlob;
        ownedDetailBlob = url;
        detailPart = part;
        detailSrc = url;
        if (!fitSize[0] && nw > 0 && nh > 0) fitSize = [nw, nh];
        if (previous) URL.revokeObjectURL(previous);
      }
      await nextPaint();
    } finally {
      lastFrameDoneAt = performance.now();
      frameInFlight = false;
      if (pendingPull) void pumpFrame();
    }
  }

  function showCaption() {
    captionShown = true;
    clearTimeout(captionTimer);
    captionTimer = setTimeout(() => { captionShown = false; }, CAPTION_MS);
  }

  function applyPhoto(next, { resetZoom = true } = {}) {
    const previous = photo;
    const same = samePhoto(previous, next);
    photo = next;
    if (!next) {
      emptyReason = 'empty';
      fitSrc = '';
      detailSrc = '';
      uncroppedCrop = null;
      fitSize = [0, 0];
      nativeSize = [0, 0];
      revokeFitBlob();
      revokeDetailBlob();
      clearZoom(false);
      void invoke('second_window_frame', { photoPath: '', maxDim: 1 }).catch(() => {});
      return;
    }
    const gradeChanged =
      !same ||
      previous.rating !== next.rating ||
      previous.flag !== next.flag ||
      previous.colorLabel !== next.colorLabel;
    if (gradeChanged) showCaption();
    if (!same) {
      if (resetZoom) clearZoom(false);
      fitSize = [0, 0];
      nativeSize = [next.width || 0, next.height || 0];
      uncroppedCrop = null;
      if (previous?.assetId && previous.assetId !== next.assetId) {
        forgetStoredPreviews(`library:${previous.assetId}:`);
      }
      void showStored(next);
    }
    if (next.develop && (!same || !previous?.develop)) {
      requestFrame(true);
    } else if (!next.develop && previous?.develop) {
      uncroppedCrop = null;
      void invoke('second_window_frame', { photoPath: '', maxDim: 1 }).catch(() => {});
    }
  }

  function onIncomingPhoto(next) {
    latestPhoto = next;
    if (locked) {
      // Keep the locked photo pinned; still reflect grade changes if main is on it.
      if (next && samePhoto(photo, next)) {
        const gradeChanged =
          photo.rating !== next.rating ||
          photo.flag !== next.flag ||
          photo.colorLabel !== next.colorLabel;
        photo = { ...photo, rating: next.rating, flag: next.flag, colorLabel: next.colorLabel, develop: next.develop };
        if (gradeChanged) showCaption();
      }
      return;
    }
    applyPhoto(next);
  }

  function setLocked(nextLocked) {
    if (!photo && nextLocked) return;
    if (locked === nextLocked) return;
    locked = nextLocked;
    showCaption();
    if (!locked) {
      if (latestPhoto && !samePhoto(photo, latestPhoto)) {
        applyPhoto(latestPhoto);
      } else if (photo?.develop) {
        requestFrame(true);
      }
    } else if (!isLiveDevelop()) {
      void invoke('second_window_frame', { photoPath: '', maxDim: 1 }).catch(() => {});
    }
  }

  function onPhotoRemoved(assetId) {
    if (!photo?.assetId || String(photo.assetId) !== String(assetId)) return;
    locked = false;
    if (latestPhoto && String(latestPhoto.assetId) !== String(assetId)) {
      applyPhoto(latestPhoto);
      return;
    }
    latestPhoto = null;
    applyPhoto(null);
    emptyReason = 'removed';
  }

  function checkLockedAlive() {
    if (!locked || !photo?.assetId) return;
    const id = String(photo.assetId);
    void libraryAssetDetails(id).then(
      (details) => { if (!details) onPhotoRemoved(id); },
      (error) => { if (isMissingAsset(error)) onPhotoRemoved(id); },
    );
  }

  function onRenamed({ from, to, assetId }) {
    if (latestPhoto && (latestPhoto.path === from || (assetId && latestPhoto.assetId === assetId))) {
      latestPhoto = { ...latestPhoto, path: to };
    }
    if (photo && (photo.path === from || (assetId && photo.assetId === assetId))) {
      photo = { ...photo, path: to };
      showCaption();
    }
  }

  function wear(look) {
    for (const [name, value] of look) {
      if (name === 'lang') {
        if (value) setLanguage(value);
      } else if (value === null) {
        document.documentElement.removeAttribute(name);
      } else {
        document.documentElement.setAttribute(name, value);
      }
    }
  }

  const greet = () => sendToMain({ type: document.hidden ? 'away' : 'hello' });

  function onDevelopView(next) {
    const prev = developView;
    developView = next;
    if (!isLiveDevelop() || next.path !== photo?.path) return;
    const cropChanged = JSON.stringify(prev.crop) !== JSON.stringify(next.crop);
    const beforeChanged = prev.before !== next.before || prev.beforeRev !== next.beforeRev;
    if (beforeChanged) showCaption();
    if (beforeChanged || cropChanged || prev.cropTool !== next.cropTool) {
      requestFrame(beforeChanged || !next.cropTool);
      if (cropChanged) scheduleSettle();
    }
  }

  function onPresented({ payload }) {
    if (!isLiveDevelop() || document.hidden || payload?.photoId !== photo?.path) return;
    if (payload.region) return;
    if (payload.baseline && !activeBefore()) return;
    if (!payload.baseline && activeBefore()) return;
    requestFrame(Boolean(payload.baseline));
    scheduleSettle();
  }

  function onRefined({ payload }) {
    if (!isLiveDevelop() || document.hidden || payload !== photo?.path) return;
    requestFrame(true);
  }

  // Click to zoom 100% at the clicked point; click again to return to fit;
  // drag to pan while zoomed.
  let drag = null;

  function zoomAtPoint(clientX, clientY) {
    if (!photo || !(fitSrc || detailSrc)) return;
    if (zoom > 1.001) {
      clearZoom(true);
      showCaption();
      return;
    }
    const target = oneToOneZoom();
    const cx = Math.max(-fitBox.width / 2, Math.min(fitBox.width / 2, clientX - viewport.width / 2));
    const cy = Math.max(-fitBox.height / 2, Math.min(fitBox.height / 2, clientY - viewport.height / 2));
    const clamped = clampPan(cx * (1 - target), cy * (1 - target), target);
    zoom = target;
    panX = clamped.x;
    panY = clamped.y;
    showCaption();
    if (isLiveDevelop()) {
      requestFrame(true);
    } else if (usesFileForZoom(photo)) {
      void loadLibraryFull(photo);
    }
  }

  function zoomBy(factor, { clientX, clientY }) {
    if (!photo || !(fitSrc || detailSrc)) return;
    const next = Math.min(oneToOneZoom() * 4, zoom * factor);
    if (next <= 1.001) {
      if (zoom > 1.001) clearZoom(true);
      return;
    }
    const x = clientX - viewport.width / 2;
    const y = clientY - viewport.height / 2;
    const ratio = next / zoom;
    const clamped = clampPan(x - (x - panX) * ratio, y - (y - panY) * ratio, next);
    const entering = zoom <= 1.001;
    zoom = next;
    panX = clamped.x;
    panY = clamped.y;
    showCaption();
    if (isLiveDevelop()) {
      requestFrame(false);
      scheduleSettle();
    } else if (entering && usesFileForZoom(photo)) {
      void loadLibraryFull(photo);
    }
  }

  function toggleZoomCenter() {
    zoomAtPoint(viewport.width / 2, viewport.height / 2);
  }

  function onStagePointerDown(event) {
    if (event.button !== 0 || !photo || !(fitSrc || detailSrc)) return;
    if (event.target instanceof Element && event.target.closest('button, .caption, [role="menu"]')) return;
    closeContextMenu();
    drag = {
      x: event.clientX,
      y: event.clientY,
      startPanX: panX,
      startPanY: panY,
      pointerId: event.pointerId,
      moved: false,
    };
    if (zoom > 1.001) {
      event.currentTarget.setPointerCapture?.(event.pointerId);
    }
  }

  function onStagePointerMove(event) {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const dx = event.clientX - drag.x;
    const dy = event.clientY - drag.y;
    if (!drag.moved && Math.hypot(dx, dy) > DRAG_THRESHOLD) {
      drag.moved = true;
      if (zoom > 1.001) dragging = true;
    }
    if (drag.moved && zoom > 1.001) {
      const clamped = clampPan(drag.startPanX + dx, drag.startPanY + dy, zoom);
      panX = clamped.x;
      panY = clamped.y;
      if (isLiveDevelop()) {
        requestFrame(false);
        scheduleSettle();
      }
    }
  }

  function onStagePointerUp(event) {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const wasMoved = drag.moved;
    drag = null;
    if (dragging) {
      dragging = false;
      if (isLiveDevelop()) requestFrame(true);
    }
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) {
      event.currentTarget.releasePointerCapture?.(event.pointerId);
    }
    if (!wasMoved) zoomAtPoint(event.clientX, event.clientY);
  }

  function onStagePointerCancel(event) {
    if (!drag || event.pointerId !== drag.pointerId) return;
    drag = null;
    dragging = false;
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) {
      event.currentTarget.releasePointerCapture?.(event.pointerId);
    }
  }

  async function syncFullscreenState() {
    if (!appWindow?.isFullscreen) return;
    fullscreen = await appWindow.isFullscreen().catch(() => fullscreen);
  }

  async function toggleFullscreen() {
    if (!appWindow?.setFullscreen) return;
    const current = await appWindow.isFullscreen().catch(() => fullscreen);
    await appWindow.setFullscreen(!current).catch(() => {});
    fullscreen = !current;
  }

  function closeSelf() {
    void invoke('toggle_second_window').catch(() => {});
  }

  function onContextMenu(event) {
    const groups = [
      [
        {
          id: 'follow',
          label: t('secondWindow.follow'),
          selected: !locked,
          onselect: () => setLocked(false),
        },
        {
          id: 'lock',
          label: t('secondWindow.lock'),
          icon: 'lock',
          selected: locked,
          disabled: !photo,
          onselect: () => setLocked(true),
        },
      ],
      [
        {
          id: 'zoom',
          label: zoom > 1.001 ? t('secondWindow.zoomFit') : t('secondWindow.zoomIn'),
          icon: zoom > 1.001 ? 'zoom-out' : 'zoom-in',
          disabled: !photo || !(fitSrc || detailSrc),
          onselect: toggleZoomCenter,
        },
        {
          id: 'fullscreen',
          label: fullscreen ? t('secondWindow.exitFullscreen') : t('secondWindow.fullscreen'),
          selected: fullscreen,
          onselect: () => void toggleFullscreen(),
        },
      ],
      [
        {
          id: 'close',
          label: t('secondWindow.close'),
          shortcut: 'global.secondWindow',
          onselect: closeSelf,
        },
      ],
    ];
    openContextMenu(event, groups);
  }

  async function onkeydown(event) {
    if (contextMenu.open) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      // Escape leaves fullscreen first and never closes the window.
      const isFs = await appWindow?.isFullscreen?.().catch(() => fullscreen);
      if (isFs) {
        await appWindow?.setFullscreen?.(false).catch(() => {});
        fullscreen = false;
      } else if (zoom > 1.001) {
        clearZoom(true);
      }
      return;
    }
    if (
      event.code === 'KeyL' &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !event.shiftKey &&
      !event.repeat &&
      photo
    ) {
      event.preventDefault();
      setLocked(!locked);
      return;
    }
    sendToMain({
      type: 'key',
      shown: photo && { path: photo.path, assetId: photo.assetId, variantId: photo.variantId },
      locked,
      event: {
        code: event.code,
        key: event.key,
        ctrlKey: event.ctrlKey,
        metaKey: event.metaKey,
        altKey: event.altKey,
        shiftKey: event.shiftKey,
        repeat: event.repeat,
      },
    });
  }

  function onResize() {
    const prevScale = zoom > 1.001 ? zoom / oneToOneZoom() : 0;
    viewport = { width: window.innerWidth || 1280, height: window.innerHeight || 720 };
    if (prevScale > 0) {
      zoom = Math.max(1.01, prevScale * oneToOneZoom());
      const clamped = clampPan(panX, panY, zoom);
      panX = clamped.x;
      panY = clamped.y;
    }
    void syncFullscreenState();
    if (isLiveDevelop()) scheduleSettle();
  }

  function onFocus() {
    void syncFullscreenState();
    if (isLiveDevelop()) scheduleSettle();
  }

  $effect(() => {
    let disposed = false;
    const unlisteners = [];
    const bind = (eventName, handler) => {
      void listen?.(eventName, handler)?.then((off) => {
        if (disposed) off?.();
        else if (off) unlisteners.push(off);
      })?.catch(() => {});
    };

    bind(TO_SECOND, ({ payload }) => {
      if (!payload) return;
      if (payload.type === 'ask') greet();
      else if (payload.type === 'photo') onIncomingPhoto(payload.photo);
      else if (payload.type === 'look') wear(payload.look);
      else if (payload.type === 'develop-view') onDevelopView(payload);
      else if (payload.type === 'frame' && isLiveDevelop() && payload.path === photo?.path) {
        requestFrame(false);
        scheduleSettle();
      } else if (payload.type === 'removed') onPhotoRemoved(payload.assetId);
      else if (payload.type === 'check-alive') checkLockedAlive();
      else if (payload.type === 'renamed') onRenamed(payload);
    });
    bind('native-preview://presented', onPresented);
    bind('second-window://refined', onRefined);

    const onStoredUpdated = ({ detail }) => {
      if (!photo || isLiveDevelop() || String(detail?.assetId) !== photo.assetId) return;
      if ((detail.variantId || null) === photo.variantId) {
        void showStored(photo, { full: zoom > 1.001 });
      }
    };
    window.addEventListener('redlnx:library-preview-updated', onStoredUpdated);
    void syncFullscreenState();
    greet();

    return () => {
      disposed = true;
      clearTimeout(movingTimer);
      clearTimeout(settleTimer);
      clearTimeout(captionTimer);
      window.removeEventListener('redlnx:library-preview-updated', onStoredUpdated);
      for (const off of unlisteners) off();
      revokeFitBlob();
      revokeDetailBlob();
    };
  });
</script>

<svelte:window {onkeydown} onresize={onResize} onfocus={onFocus} />
<svelte:document
  onvisibilitychange={() => {
    greet();
    if (!document.hidden && isLiveDevelop()) scheduleSettle();
  }}
/>

<main
  use:wheelZoom={{ onzoom: zoomBy, plain: true }}
  class="stage"
  class:has-photo={Boolean(photo && (fitSrc || detailSrc))}
  class:zoomed={zoom > 1.001}
  class:dragging
  onpointerdown={onStagePointerDown}
  onpointermove={onStagePointerMove}
  onpointerup={onStagePointerUp}
  onpointercancel={onStagePointerCancel}
  oncontextmenu={onContextMenu}
>
  {#if photo && (fitSrc || detailSrc)}
    <div
      class="frame-clip"
      style:left={`${photoRect.left}px`}
      style:top={`${photoRect.top}px`}
      style:width={`${photoRect.width}px`}
      style:height={`${photoRect.height}px`}
    >
      {#if fitSrc}
        <img
          class="photo fit"
          src={fitSrc}
          alt={basename(photo.path)}
          draggable="false"
          style:left={`${fitImageRect.left - photoRect.left}px`}
          style:top={`${fitImageRect.top - photoRect.top}px`}
          style:width={`${fitImageRect.width}px`}
          style:height={`${fitImageRect.height}px`}
        />
      {/if}
      {#if detailSrc && detailSrc !== fitSrc}
        <img
          class="photo detail"
          src={detailSrc}
          alt=""
          aria-hidden="true"
          draggable="false"
          style:left={`${detailStyle.left - photoRect.left}px`}
          style:top={`${detailStyle.top - photoRect.top}px`}
          style:width={`${detailStyle.width}px`}
          style:height={`${detailStyle.height}px`}
        />
      {/if}
    </div>
  {:else if !photo || emptyReason !== 'empty'}
    <div class="empty" role="status">
      <span class="empty-icon" aria-hidden="true">{@html ICONS.monitor(32)}</span>
      <span class="empty-label">{t(`secondWindow.${emptyReason}`)}</span>
    </div>
  {/if}

  {#if locked && photo}
    <button
      type="button"
      class="lock-badge"
      aria-pressed="true"
      title={t('secondWindow.follow')}
      onclick={() => setLocked(false)}
    >
      <MenuIcon name="lock" size={14} />
      <span>{t('secondWindow.locked')}</span>
    </button>
  {/if}

  {#if photo}
    <div
      class="caption"
      class:shown={captionVisible}
      onpointerenter={() => (barHover = true)}
      onpointerleave={() => (barHover = false)}
    >
      {#if activeBefore()}
        <span class="tag">{t('secondWindow.before')}</span>
      {/if}
      <span class="name">{basename(photo.path)}</span>
      {#if zoomPercent > 0}
        <span class="tag">{zoomPercent}%</span>
      {/if}
      {#if photo.colorLabel > 0}
        <GradingGlyph kind="color" value={photo.colorLabel} tone={colorToken(photo.colorLabel)} size={13} />
      {/if}
      {#if photo.flag}
        <GradingGlyph kind="flag" value={photo.flag} size={14} />
      {/if}
      {#if photo.rating}
        <span class="stars">
          {#each { length: photo.rating } as _, star (star)}
            <GradingGlyph kind="rating" value={1} size={14} />
          {/each}
        </span>
      {/if}
      <span class="divider" aria-hidden="true"></span>
      <button
        type="button"
        class="chip-btn"
        class:active={locked}
        aria-label={locked ? t('secondWindow.follow') : t('secondWindow.lock')}
        aria-pressed={locked}
        title={locked ? t('secondWindow.follow') : t('secondWindow.lock')}
        onclick={() => setLocked(!locked)}
      >
        <MenuIcon name="lock" size={14} />
      </button>
      <button
        type="button"
        class="chip-btn"
        class:active={zoom > 1.001}
        aria-label={zoom > 1.001 ? t('secondWindow.zoomFit') : t('secondWindow.zoomIn')}
        aria-pressed={zoom > 1.001}
        title={zoom > 1.001 ? t('secondWindow.zoomFit') : t('secondWindow.zoomIn')}
        onclick={toggleZoomCenter}
      >
        <MenuIcon name={zoom > 1.001 ? 'zoom-out' : 'zoom-in'} size={14} />
      </button>
    </div>
  {/if}
</main>

<ContextMenu />

<style>
  .stage {
    position: fixed;
    inset: 0;
    overflow: hidden;
    background: var(--viewer-bg-carbon);
    touch-action: none;
    user-select: none;
  }

  .stage.has-photo {
    cursor: zoom-in;
  }

  .stage.zoomed {
    cursor: grab;
  }

  .stage.dragging {
    cursor: grabbing;
  }

  .frame-clip {
    position: absolute;
    overflow: hidden;
    pointer-events: none;
  }

  .photo {
    position: absolute;
    display: block;
    max-width: none;
    max-height: none;
    pointer-events: none;
  }

  .empty {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-xs);
    color: var(--media-text-muted);
    font: var(--fs-sm) / 1.4 var(--mono);
  }

  .empty-icon {
    display: inline-flex;
    opacity: 0.6;
  }

  .empty-label {
    letter-spacing: var(--track-wide);
  }

  .lock-badge {
    position: fixed;
    inset-block-start: var(--space-md);
    inset-inline-end: var(--space-md);
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-2xs) var(--space-sm);
    border: 1px solid var(--primary-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    font: 600 var(--fs-xs) / 1.2 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
  }

  .lock-badge :global(.menu-icon) {
    color: var(--primary);
  }

  .lock-badge:hover,
  .lock-badge:focus-visible {
    border-color: var(--primary);
    background: var(--overlay-chip-bg);
    box-shadow: var(--focus-ring);
    outline: none;
  }

  .caption {
    position: fixed;
    inset-block-end: var(--space-md);
    inset-inline-start: 50%;
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    max-width: 84%;
    margin: 0;
    padding: var(--space-2xs) var(--space-sm);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    font: var(--fs-sm) / 1.4 var(--mono);
    opacity: 0;
    transform: translateX(-50%);
    transition: opacity var(--dur-slow) var(--ease-out);
  }

  :global([dir='rtl']) .caption {
    transform: translateX(50%);
  }

  .caption.shown {
    opacity: 1;
    transition-duration: var(--dur-fade);
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tag {
    flex: none;
    padding: 0 var(--space-2xs);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg-soft);
    color: var(--overlay-chip-text-muted);
    font: 600 var(--fs-2xs) / 1.5 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .stars {
    display: inline-flex;
    flex: none;
    gap: var(--space-3xs);
  }

  .divider {
    flex: none;
    width: 1px;
    height: var(--space-sm);
    background: var(--overlay-chip-border);
  }

  .chip-btn {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--overlay-chip-text-muted);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover),
      background var(--dur-fast) var(--ease-hover);
  }

  .chip-btn:hover,
  .chip-btn:focus-visible {
    border-color: var(--overlay-chip-border);
    background: var(--surface-glint-strong);
    color: var(--overlay-chip-text);
    outline: none;
  }

  .chip-btn.active {
    border-color: var(--primary-border);
    background: var(--primary-bg);
    color: var(--primary);
  }
</style>
