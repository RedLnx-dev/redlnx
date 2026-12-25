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

import { getState, subscribe } from './state.js';
import { subscribePreviewZoom } from './preview-zoom-state.js';
import { onPresented, setNativeReference, setNativeViewport } from './renderSession.js';
import { displaySize } from './display-size.js';

const GEOMETRY_PREVIEW_EVENT = 'redlnx:native-geometry-preview';

// The edit's crop on the oriented frame, which the render cuts from the whole
// scaled base, or null when the canvas is the whole frame: no crop, a full
// frame crop, or the crop tool's crop-neutral render.
function appliedCrop(state) {
  const crop = state?.adjustments?.transform?.crop;
  if (state?.cropTool || !crop?.enabled) return null;
  const left = Number(crop.left ?? 0);
  const top = Number(crop.top ?? 0);
  const right = Number(crop.right ?? 1);
  const bottom = Number(crop.bottom ?? 1);
  if (!(left >= 0 && top >= 0 && right <= 1 && bottom <= 1 && left < right && top < bottom)) return null;
  if (left === 0 && top === 0 && right === 1 && bottom === 1) return null;
  return { left, top, right, bottom };
}

const cropKey = (crop) => (crop ? `${crop.left},${crop.top},${crop.right},${crop.bottom}` : '');

export function nativePaneRect(pane) {
  const rect = pane.getBoundingClientRect();
  const style = getComputedStyle(pane);
  const inset = (edge) =>
    (Number.parseFloat(style.getPropertyValue(`padding-${edge}`)) || 0) +
    (Number.parseFloat(style.getPropertyValue(`border-${edge}-width`)) || 0);
  const left = inset('left');
  const top = inset('top');
  return {
    x: rect.x + left,
    y: rect.y + top,
    width: Math.max(1, rect.width - left - inset('right')),
    height: Math.max(1, rect.height - top - inset('bottom')),
  };
}

export function setNativeGeometryPreview(options = {}) {
  const detail = { ...options, completion: null };
  window.dispatchEvent(new CustomEvent(GEOMETRY_PREVIEW_EVENT, { detail }));
  return options.wait ? (detail.completion ?? Promise.resolve()) : undefined;
}

function viewerBackdrop(areaEl) {
  const key = areaEl.dataset.viewerBackground || 'charcoal';
  const value = getComputedStyle(areaEl).getPropertyValue('--me-viewer-bg').trim();
  let rgb = null;
  const hex = value.match(/^#([0-9a-f]{6})$/i)?.[1];
  if (hex) {
    rgb = [0, 2, 4].map((offset) => Number.parseInt(hex.slice(offset, offset + 2), 16));
  } else {
    const channels = value.match(/[\d.]+/g)?.slice(0, 3).map(Number);
    if (channels?.length === 3 && channels.every((channel) => Number.isFinite(channel))) {
      rgb = channels.map((channel) => Math.round(Math.max(0, Math.min(255, channel))));
    }
  }
  return { key, rgba: [...(rgb || [40, 40, 42]), 255] };
}

// The viewer element names the ends whose clipped pixels it marks.
function clippingWarning(areaEl) {
  const ends = (areaEl.dataset.clipping || '').split(' ');
  return { highlights: ends.includes('highlights'), shadows: ends.includes('shadows') };
}

export function setupNativePreview({
  areaEl,
  imageEl,
  onIneligible,
  onEligibilityChange,
  onBaselineMissing,
} = {}) {
  // The pane beside the edit in the side-by-side and reference views.
  const comparePane = () => areaEl.querySelector?.('.manual-edit-preview-compare-pane') || null;
  let referenceAsset = null;
  if (!areaEl?.getBoundingClientRect || !imageEl) return () => {};
  let state = getState();
  let zoom = { zoom: 1, panX: 0, panY: 0, ready: false, viewport: { x: 0, y: 0, width: 1, height: 1 } };
  let frame = 0;
  let lastEligible = null;
  let viewportInFlight = false;
  let pendingViewport = null;
  let previewRotationDegrees = 0;
  let previewCrop = null;
  let previewGeometryActive = false;

  // The viewport is a geometry publication, so only the state it actually
  // reads may schedule one: a colour edit does not move the pane and must not
  // pay a DOM measure plus an IPC. Mode/eligibility and the oriented frame size
  // are geometry; `adjustments` is not, except the applied crop, compared by
  // value.
  const VIEWPORT_FIELDS = [
    'photoPath',
    'width',
    'height',
    'captureMetadata',
    'showBaseline',
    'compareMode',
    'splitPosition',
    'showReference',
    'referencePhoto',
  ];
  let viewportRefs = null;

  function viewportStateChanged(next) {
    const refs = [...VIEWPORT_FIELDS.map((field) => next[field]), cropKey(appliedCrop(next))];
    const previous = viewportRefs;
    viewportRefs = refs;
    if (!previous) return true;
    for (let index = 0; index < refs.length; index += 1) {
      if (!Object.is(refs[index], previous[index])) return true;
    }
    return false;
  }

  function zoomChanged(next) {
    const view = next.viewport || {};
    const current = zoom.viewport || {};
    return (
      next.zoom !== zoom.zoom ||
      next.panX !== zoom.panX ||
      next.panY !== zoom.panY ||
      next.ready !== zoom.ready ||
      view.x !== current.x ||
      view.y !== current.y ||
      view.width !== current.width ||
      view.height !== current.height
    );
  }

  function mode() {
    const side = !!comparePane();
    if (state.showReference && state.referencePhoto) return side ? 'reference' : 'ordinary';
    if (!state.showBaseline) return 'ordinary';
    switch (state.compareMode) {
      case 'split':
      case 'split-tb':
        return state.compareMode;
      case 'side':
      case 'side-tb':
        return side ? 'side' : 'ordinary';
      default:
        return 'baseline';
    }
  }

  // The reference photo is uploaded once when it changes; the presenter keeps
  // it while the developed photo changes.
  function syncReference(force = false) {
    const assetId = state.referencePhoto?.assetId || null;
    if (!force && assetId === referenceAsset) return;
    referenceAsset = assetId;
    void setNativeReference(assetId).catch((error) => {
      console.warn('[native-preview] reference unavailable', error);
      if (referenceAsset === assetId) referenceAsset = null;
    });
  }

  function active() {
    const section = areaEl.closest?.('.content-section');
    return section
      ? section.classList.contains('active')
      : areaEl.isConnected !== false;
  }

  function updateEligibility() {
    const eligible = active();
    if (lastEligible === eligible) return eligible;
    if (!eligible) {
      previewRotationDegrees = 0;
      previewCrop = null;
      previewGeometryActive = false;
      onIneligible?.();
    }
    lastEligible = eligible;
    onEligibilityChange?.(eligible);
    return eligible;
  }

  async function drainViewport() {
    viewportInFlight = true;
    try {
      while (pendingViewport) {
        const { viewport, waiters } = pendingViewport;
        pendingViewport = null;
        const parked = await setNativeViewport(viewport);
        const shows = viewport.active && viewport.mode !== 'ordinary';
        if (shows && viewport.mode !== 'reference' && parked?.baseline === false) {
          onBaselineMissing?.();
        }
        if (shows && viewport.mode === 'reference' && parked?.reference === false) {
          syncReference(true);
        }
        for (const resolve of waiters) resolve();
      }
    } finally {
      viewportInFlight = false;
      if (pendingViewport) void drainViewport();
    }
  }

  function sendViewport(viewport, wait = false) {
    let resolveApplied = null;
    const completion = wait
      ? new Promise((resolve) => {
          resolveApplied = resolve;
        })
      : undefined;
    if (pendingViewport) {
      pendingViewport.viewport = viewport;
      if (resolveApplied) pendingViewport.waiters.push(resolveApplied);
    } else {
      pendingViewport = { viewport, waiters: resolveApplied ? [resolveApplied] : [] };
    }
    if (!viewportInFlight) void drainViewport();
    return completion;
  }

  function publish(wait = false) {
    frame = 0;
    const currentMode = mode();
    const isActive = active();
    updateEligibility();
    const pane = imageEl.parentElement || areaEl;
    const rect = nativePaneRect(pane);
    const beside = comparePane();
    const viewer = areaEl.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    return sendViewport({
      active: isActive,
      cssX: rect.x,
      cssY: rect.y,
      cssWidth: rect.width,
      cssHeight: rect.height,
      viewerRect: { x: viewer.x, y: viewer.y, width: Math.max(1, viewer.width), height: Math.max(1, viewer.height) },
      // The oriented frame, not the sensor frame (`state.width/height`, landscape
      // for portrait shots): the presenter derives its resolution demand from it,
      // and a sensor frame would understate it so a zoomed portrait never refines.
      frameWidth: displaySize(state).width,
      frameHeight: displaySize(state).height,
      dpr,
      fit: 'contain',
      zoom: zoom.zoom || 1,
      panX: zoom.panX || 0,
      panY: zoom.panY || 0,
      surfaceWidth: Math.max(1, Math.round(window.innerWidth * dpr)),
      surfaceHeight: Math.max(1, Math.round(window.innerHeight * dpr)),
      previewRotationDegrees,
      previewCrop,
      // The canvas is this window of the whole scaled frame: the presenter
      // asks for a whole frame large enough that the window fills the pane.
      appliedCrop: previewCrop ? null : appliedCrop(state),
      previewGeometryActive,
      mode: currentMode,
      splitPosition: state.splitPosition ?? 0.5,
      compareRect: beside ? nativePaneRect(beside) : null,
      viewerBackdrop: viewerBackdrop(areaEl),
      clipping: clippingWarning(areaEl),
    }, wait);
  }

  function publishNow(wait = false) {
    if (frame) window.cancelAnimationFrame(frame);
    frame = 0;
    return publish(wait);
  }

  function schedule() {
    updateEligibility();
    if (frame) return;
    frame = window.requestAnimationFrame(() => publish());
  }

  function onGeometryPreview(event) {
    const detail = event?.detail || {};
    if (Object.hasOwn(detail, 'rotationDegrees')) {
      previewRotationDegrees = Number.isFinite(detail.rotationDegrees)
        ? detail.rotationDegrees
        : 0;
    }
    if (Object.hasOwn(detail, 'crop')) previewCrop = detail.crop || null;
    if (Object.hasOwn(detail, 'active')) previewGeometryActive = !!detail.active;
    if (detail.immediate || detail.wait) {
      detail.completion = publishNow(!!detail.wait);
    } else {
      schedule();
    }
  }

  const offPresented = onPresented(() => {
    if (previewGeometryActive || (!previewCrop && previewRotationDegrees === 0)) return;
    previewRotationDegrees = 0;
    previewCrop = null;
    schedule();
  });

  const offState = subscribe((next) => {
    const geometryChanged = viewportStateChanged(next);
    state = next;
    syncReference();
    if (geometryChanged) schedule();
  });
  // The zoom publishes once per animation frame already: the viewport goes
  // out in that frame, not one later.
  let zoomSubscribed = false;
  const offZoom = subscribePreviewZoom((next) => {
    const changed = zoomChanged(next);
    zoom = next;
    if (changed) zoomSubscribed ? publishNow() : schedule();
  });
  zoomSubscribed = true;
  const resize = new ResizeObserver(schedule);
  resize.observe(areaEl);
  if (imageEl.parentElement && imageEl.parentElement !== areaEl) {
    resize.observe(imageEl.parentElement);
  }
  const mutation = new MutationObserver(schedule);
  mutation.observe(areaEl, {
    attributes: true,
    attributeFilter: ['class', 'data-viewer-background', 'data-clipping'],
  });
  const section = areaEl.closest?.('.content-section');
  if (section) mutation.observe(section, { attributes: true, attributeFilter: ['class'] });
  window.addEventListener('resize', schedule);
  window.addEventListener(GEOMETRY_PREVIEW_EVENT, onGeometryPreview);
  schedule();

  return () => {
    if (frame) window.cancelAnimationFrame(frame);
    offState();
    offZoom();
    resize.disconnect();
    mutation.disconnect();
    window.removeEventListener('resize', schedule);
    window.removeEventListener(GEOMETRY_PREVIEW_EVENT, onGeometryPreview);
    offPresented();
    if (lastEligible !== false) {
      onIneligible?.();
      onEligibilityChange?.(false);
    }
    sendViewport({
      active: false,
      cssX: 0,
      cssY: 0,
      cssWidth: 1,
      cssHeight: 1,
      frameWidth: 1,
      frameHeight: 1,
      dpr: window.devicePixelRatio || 1,
      fit: 'contain',
      zoom: 1,
      panX: 0,
      panY: 0,
      surfaceWidth: Math.max(1, Math.round((window.innerWidth || 1) * (window.devicePixelRatio || 1))),
      surfaceHeight: Math.max(1, Math.round((window.innerHeight || 1) * (window.devicePixelRatio || 1))),
      previewRotationDegrees: 0,
      previewCrop: null,
      previewGeometryActive: false,
      mode: 'ordinary',
      viewerBackdrop: viewerBackdrop(areaEl),
    });
  };
}
