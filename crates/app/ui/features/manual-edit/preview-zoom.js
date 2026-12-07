// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

import { showToast } from '../../shared/toast.js';
import { t } from '../../i18n/index.js';
import { getState, subscribe } from './state.js';
import { registerShortcutHandler } from '../../core/shortcuts.js';
import {
  activatePreviewZoom,
  deactivatePreviewZoom,
  publishPreviewZoom,
} from './preview-zoom-state.js';

export {
  fitPreviewZoom,
  getPreviewZoomState,
  oneToOnePreviewZoom,
  setPreviewZoom,
  subscribePreviewZoom,
} from './preview-zoom-state.js';

const MIN_ZOOM = 1;
const MAX_ZOOM = 6;
const ZOOM_STEP = 1.2;
const ZOOM_EPSILON = 1e-3;
// A released drag glides on: its velocity over the last pointer samples,
// release included, decaying per millisecond, until it is slower than a
// pixel per second. A pointer held still before the release, or a slow one,
// stops where it is.
const GLIDE_SAMPLE_MS = 60;
const GLIDE_REST_MS = 40;
const GLIDE_DECAY_PER_MS = 0.995;
const GLIDE_MIN_SPEED = 0.12;
const GLIDE_STOP_SPEED = 0.001;

/// The zoom at which `box` - a rectangle in image fractions - fills the pane,
/// given the pane box and the fitted size of the photo inside it.
///
/// Not derivable from the published viewport, which is clamped to 1 per axis:
/// when the photo's orientation disagrees with the pane's, the clamp hides the
/// binding axis. Works in fitted pixels and fractions only.
export function zoomFactorForBox(box, metrics) {
  const width = Math.max(1e-4, Number(box?.width) || 0);
  const height = Math.max(1e-4, Number(box?.height) || 0);
  if (!(metrics?.contentW > 0) || !(metrics?.contentH > 0)) return 1;
  return Math.min(
    metrics.boxW / (metrics.contentW * width),
    metrics.boxH / (metrics.contentH * height),
  );
}

export function setupPreviewZoom({ imageEl, areaEl, onFullResChange }) {
  if (!imageEl || !areaEl) return () => {};

  let zoom = 1;
  let panX = 0;
  let panY = 0;
  let lastResetForPath = null;
  let publishFrame = null;
  let lastPointerAnchor = null;
  let spaceHeld = false;
  let fullResActive = false;

  function displayMetrics() {
    const rect = imageEl.getBoundingClientRect();
    const boxW = rect.width / zoom;
    const boxH = rect.height / zoom;
    const naturalW = imageEl.naturalWidth || 0;
    const naturalH = imageEl.naturalHeight || 0;
    if (naturalW <= 0 || naturalH <= 0 || boxW <= 0 || boxH <= 0) {
      return { boxW, boxH, contentW: boxW, contentH: boxH };
    }
    const fitScale = Math.min(boxW / naturalW, boxH / naturalH);
    return {
      boxW,
      boxH,
      contentW: naturalW * fitScale,
      contentH: naturalH * fitScale,
    };
  }

  function clampPan() {
    if (zoom <= 1 + ZOOM_EPSILON) {
      panX = 0;
      panY = 0;
      return;
    }
    const { boxW, boxH, contentW, contentH } = displayMetrics();
    const maxX = Math.max(0, (contentW * zoom - boxW) / 2);
    const maxY = Math.max(0, (contentH * zoom - boxH) / 2);
    panX = Math.max(-maxX, Math.min(maxX, panX));
    panY = Math.max(-maxY, Math.min(maxY, panY));
  }

  function oneToOneZoom() {
    const naturalWidth = imageEl.naturalWidth || 0;
    if (naturalWidth === 0) return MAX_ZOOM;
    const { contentW } = displayMetrics();
    if (contentW <= 0) return MAX_ZOOM;
    return naturalWidth / contentW;
  }

  function maxZoom() {
    return Math.max(MAX_ZOOM, oneToOneZoom());
  }

  function snapshot() {
    const { boxW, boxH, contentW, contentH } = displayMetrics();
    const scaledWidth = contentW * zoom;
    const scaledHeight = contentH * zoom;
    const width = scaledWidth > 0 ? Math.min(1, boxW / scaledWidth) : 1;
    const height = scaledHeight > 0 ? Math.min(1, boxH / scaledHeight) : 1;
    const centerX = scaledWidth > 0 ? 0.5 - panX / scaledWidth : 0.5;
    const centerY = scaledHeight > 0 ? 0.5 - panY / scaledHeight : 0.5;
    const viewport = Object.freeze({
      x: Math.max(0, Math.min(1 - width, centerX - width / 2)),
      y: Math.max(0, Math.min(1 - height, centerY - height / 2)),
      width,
      height,
    });
    return Object.freeze({
      zoom,
      panX,
      panY,
      ready:
        imageEl.naturalWidth > 0 &&
        imageEl.naturalHeight > 0 &&
        contentW > 0 &&
        contentH > 0,
      viewport,
    });
  }

  function schedulePublish() {
    if (publishFrame) return;
    publishFrame = requestAnimationFrame(() => {
      publishFrame = null;
      publishPreviewZoom(snapshot());
    });
  }

  function applyTransform() {
    clampPan();
    imageEl.style.transformOrigin = '50% 50%';
    imageEl.style.transform = `translate(${panX}px, ${panY}px) scale(${zoom})`;
    imageEl.style.cursor = zoom > 1 + ZOOM_EPSILON ? 'grab' : '';
    const nextFullRes = zoom > 1 + ZOOM_EPSILON;
    if (nextFullRes !== fullResActive) {
      fullResActive = nextFullRes;
      onFullResChange?.(nextFullRes);
    }
    schedulePublish();
  }

  function setZoom(next, anchor) {
    stopGlide();
    const before = zoom;
    const clamped = Math.max(MIN_ZOOM, Math.min(maxZoom(), next));
    if (Math.abs(clamped - before) < 1e-4) return;
    if (anchor) {
      const ratio = clamped / before;
      panX = panX * ratio - anchor.cx * (ratio - 1);
      panY = panY * ratio - anchor.cy * (ratio - 1);
    }
    zoom = clamped;
    applyTransform();
  }

  function fit() {
    stopGlide();
    zoom = 1;
    panX = 0;
    panY = 0;
    applyTransform();
  }

  function oneToOne(anchor = null) {
    if ((imageEl.naturalWidth || 0) === 0) {
      showToast(t('manualEdit.zoom.waitLoading'), 'info');
      return;
    }
    setZoom(oneToOneZoom(), anchor);
  }

  function setView(next = {}) {
    stopGlide();
    if (Number.isFinite(next.step) && next.step !== 0) {
      setZoom(zoom * ZOOM_STEP ** next.step, next.anchor ?? null);
      return;
    }
    const metrics = displayMetrics();
    if (next.box && metrics.contentW > 0 && metrics.contentH > 0) {
      const box = next.box;
      zoom = Math.max(MIN_ZOOM, Math.min(maxZoom(), zoomFactorForBox(box, metrics)));
      const centerX = Math.max(0, Math.min(1, (Number(box.x) || 0) + box.width / 2));
      const centerY = Math.max(0, Math.min(1, (Number(box.y) || 0) + box.height / 2));
      panX = (0.5 - centerX) * metrics.contentW * zoom;
      panY = (0.5 - centerY) * metrics.contentH * zoom;
      applyTransform();
      return;
    }
    if (Number.isFinite(next.zoom)) {
      zoom = Math.max(MIN_ZOOM, Math.min(maxZoom(), next.zoom));
    }
    if (Number.isFinite(next.centerX) && metrics.contentW > 0) {
      const centerX = Math.max(0, Math.min(1, next.centerX));
      panX = (0.5 - centerX) * metrics.contentW * zoom;
    } else if (Number.isFinite(next.panX)) {
      panX = next.panX;
    }
    if (Number.isFinite(next.centerY) && metrics.contentH > 0) {
      const centerY = Math.max(0, Math.min(1, next.centerY));
      panY = (0.5 - centerY) * metrics.contentH * zoom;
    } else if (Number.isFinite(next.panY)) {
      panY = next.panY;
    }
    applyTransform();
  }

  function paneUnder(event) {
    const panes = [...(areaEl.querySelectorAll?.('.manual-edit-preview-pane') ?? [])];
    return panes.find((pane) => {
      const box = pane.getBoundingClientRect();
      return event.clientX >= box.left && event.clientX < box.right
        && event.clientY >= box.top && event.clientY < box.bottom;
    });
  }

  // Measured on the pane under the pointer: side by side, both panes have the
  // edit's size, so an anchor in either lands on the same spot of the photo.
  function anchorForEvent(event) {
    const rect = (paneUnder(event) || imageEl.parentElement || areaEl).getBoundingClientRect();
    return {
      cx: event.clientX - (rect.left + rect.width / 2),
      cy: event.clientY - (rect.top + rect.height / 2),
    };
  }

  function onWheel(event) {
    event.preventDefault();
    stopGlide();
    const unit = event.deltaMode === 1 ? 33 : event.deltaMode === 2 ? 100 : 1;
    const delta = Math.max(-100, Math.min(100, event.deltaY * unit));
    const factor = ZOOM_STEP ** (-delta / 100);
    setZoom(zoom * factor, anchorForEvent(event));
  }

  let dragging = false;
  let dragStart = null;
  let samples = [];
  let glideFrame = 0;

  function stopGlide() {
    if (glideFrame) cancelAnimationFrame(glideFrame);
    glideFrame = 0;
  }

  function glide(velocity) {
    let { x: vx, y: vy } = velocity;
    let last = performance.now();
    const step = (now) => {
      const dt = Math.min(now - last, 50);
      last = now;
      const before = { x: panX, y: panY };
      panX += vx * dt;
      panY += vy * dt;
      applyTransform();
      // An edge stops the axis it holds.
      if (panX !== before.x + vx * dt) vx = 0;
      if (panY !== before.y + vy * dt) vy = 0;
      const decay = GLIDE_DECAY_PER_MS ** dt;
      vx *= decay;
      vy *= decay;
      glideFrame = Math.hypot(vx, vy) > GLIDE_STOP_SPEED ? requestAnimationFrame(step) : 0;
    };
    glideFrame = requestAnimationFrame(step);
  }

  function releaseVelocity(event) {
    const now = performance.now();
    const lastMove = samples.at(-1);
    if (!lastMove || now - lastMove.t > GLIDE_REST_MS) return null;
    const recent = samples.filter((sample) => now - sample.t <= GLIDE_SAMPLE_MS);
    recent.push({ t: now, x: event.clientX, y: event.clientY });
    if (recent.length < 2) return null;
    const first = recent[0];
    const last = recent.at(-1);
    const dt = last.t - first.t;
    if (dt <= 0) return null;
    const velocity = { x: (last.x - first.x) / dt, y: (last.y - first.y) / dt };
    return Math.hypot(velocity.x, velocity.y) >= GLIDE_MIN_SPEED ? velocity : null;
  }

  function onPointerDown(event) {
    stopGlide();
    if (zoom <= 1 + ZOOM_EPSILON) return;
    if (event.button !== 0 && event.button !== undefined) return;
    dragging = true;
    dragStart = { x: event.clientX, y: event.clientY, panX, panY };
    samples = [{ t: performance.now(), x: event.clientX, y: event.clientY }];
    imageEl.style.cursor = 'grabbing';
    if (event.pointerId != null) imageEl.setPointerCapture(event.pointerId);
  }

  // The compare pane lets pointers through to the area, so a press on it
  // reaches the area itself; the shared pan then moves both panes.
  function onComparePointerDown(event) {
    if (event.target !== areaEl) return;
    if (!paneUnder(event)?.classList.contains('manual-edit-preview-compare-pane')) return;
    onPointerDown(event);
  }

  // The photo stays under the pointer that holds it.
  function onPointerMove(event) {
    if (!dragging) return;
    const now = performance.now();
    samples.push({ t: now, x: event.clientX, y: event.clientY });
    samples = samples.filter((sample) => now - sample.t <= GLIDE_SAMPLE_MS);
    panX = dragStart.panX + (event.clientX - dragStart.x);
    panY = dragStart.panY + (event.clientY - dragStart.y);
    applyTransform();
  }

  function onPointerEnd(event) {
    if (!dragging) return;
    dragging = false;
    dragStart = null;
    const velocity = event?.type === 'pointerup' ? releaseVelocity(event) : null;
    samples = [];
    if (velocity && !matchMedia('(prefers-reduced-motion: reduce)').matches) glide(velocity);
    imageEl.style.cursor = zoom > 1 + ZOOM_EPSILON ? 'grab' : '';
    if (event?.pointerId != null && imageEl.hasPointerCapture?.(event.pointerId)) {
      imageEl.releasePointerCapture(event.pointerId);
    }
  }

  function rememberPointer(event) {
    lastPointerAnchor = anchorForEvent(event);
  }

  function onImageLoad() {
    schedulePublish();
  }

  // Only a double click on the photo or the empty viewer zooms: on a tool's
  // overlay or a control it belongs to that tool (two quick dabs or spots).
  function onPhotoSurface(target) {
    return target === areaEl
      || target?.classList?.contains('manual-edit-preview-pane')
      || target?.classList?.contains('manual-edit-preview-image');
  }

  function onDoubleClick(event) {
    event.preventDefault();
    if (getState().cropTool || !onPhotoSurface(event.target)) return;
    if (zoom > 1 + ZOOM_EPSILON) fit();
    else oneToOne(anchorForEvent(event));
  }

  function holdZoom() {
    if (spaceHeld) return;
    spaceHeld = true;
    oneToOne(lastPointerAnchor);
  }

  function releaseSpace() {
    if (!spaceHeld) return;
    spaceHeld = false;
    fit();
  }

  areaEl.addEventListener('wheel', onWheel, { passive: false });
  areaEl.addEventListener('pointermove', rememberPointer);
  imageEl.addEventListener('pointerdown', onPointerDown);
  areaEl.addEventListener('pointerdown', onComparePointerDown);
  imageEl.addEventListener('pointermove', onPointerMove);
  imageEl.addEventListener('pointerup', onPointerEnd);
  imageEl.addEventListener('pointercancel', onPointerEnd);
  areaEl.addEventListener('dblclick', onDoubleClick);
  imageEl.addEventListener('load', onImageLoad);
  const unregisterTemporaryZoom = registerShortcutHandler('develop.temporaryZoom', {
    enabled: () => Boolean(getState().adjustments),
    press: holdZoom,
    release: releaseSpace,
  });

  const initialState = getState();
  lastResetForPath = initialState?.photoPath ?? null;

  const unsubState = subscribe((state) => {
    const next = state?.photoPath ?? null;
    if (next !== lastResetForPath) {
      lastResetForPath = next;
      fit();
    }
  });

  const controller = { fit, oneToOne, setView };
  activatePreviewZoom(controller);
  applyTransform();

  return () => {
    stopGlide();
    unsubState();
    areaEl.removeEventListener('wheel', onWheel);
    areaEl.removeEventListener('pointermove', rememberPointer);
    imageEl.removeEventListener('pointerdown', onPointerDown);
    areaEl.removeEventListener('pointerdown', onComparePointerDown);
    imageEl.removeEventListener('pointermove', onPointerMove);
    imageEl.removeEventListener('pointerup', onPointerEnd);
    imageEl.removeEventListener('pointercancel', onPointerEnd);
    areaEl.removeEventListener('dblclick', onDoubleClick);
    imageEl.removeEventListener('load', onImageLoad);
    unregisterTemporaryZoom();
    if (publishFrame) cancelAnimationFrame(publishFrame);
    deactivatePreviewZoom(controller);
  };
}
