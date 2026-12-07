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

import { parseFrameEnvelope } from './frame-envelope.js';
import { channelSubscribed } from './preview-telemetry.js';

const frameCallbacks = new Set();
const errorCallbacks = new Set();
const refineStartCallbacks = new Set();
const presentedCallbacks = new Set();
const withheldCallbacks = new Set();
const scopeReadyCallbacks = new Set();
const settledFrameCallbacks = new Set();
const scopeDemandCallbacks = new Set();
let settledFrame = null;
let scopeDemand = { histogram: false, waveform: false, vectorscope: false };

let currentPhotoId = null;
let lastGeneration = 0;
let listenersAttached = false;
let openRequest = 0;
let frameChannel = null;
let subscribing = null;
let closing = null;
let subscriptionId = null;
let deliveryIndex = 0;

// Resolved at USE, not at module load: `core/tauri.js` captures
// `window.__TAURI__` the first time it is evaluated, and the develop transport
// must not inherit whatever the global happened to be at that moment.
function tauriCore() {
  return globalThis.window?.__TAURI__?.core;
}

function requireInvoke() {
  const core = tauriCore();
  if (!core?.invoke) {
    throw new Error('Tauri runtime not available — manual-edit screen needs the desktop shell.');
  }
  return (command, args) => core.invoke(command, args);
}

function ackFrameBody(delivery) {
  const core = tauriCore();
  if (!core?.invoke) {
    console.error('[renderSession] no Tauri runtime to ack the frame body');
    return;
  }
  const send = () =>
    core
      .invoke('ack_render_frame', { subscriptionId, deliveryIndex: delivery })
      .catch((error) =>
        console.error('[renderSession] frame ack failed, the sink stays blocked', error)
      );
  if (subscriptionId !== null) {
    void send();
    return;
  }
  if (!subscribing) {
    console.error('[renderSession] a frame body arrived with no subscription to ack it against');
    return;
  }
  void subscribing.then(send).catch(() => {});
}

function deliverFrame(message) {
  deliveryIndex += 1;
  const delivery = deliveryIndex;
  try {
    const receivedAt = performance.now();
    let frame;
    try {
      frame = parseFrameEnvelope(message);
    } catch (error) {
      console.error('[renderSession] malformed frame envelope, nothing painted', error);
      return;
    }
    const parseMs = performance.now() - receivedAt;
    if (frame.photoId !== currentPhotoId) return;
    if (!(frame.generation > lastGeneration)) {
      console.warn(
        `[renderSession] stale frame gen=${frame.generation} last=${lastGeneration} dropped`
      );
      return;
    }
    lastGeneration = frame.generation;
    for (const callback of frameCallbacks) {
      callback({
        photoId: frame.photoId,
        generation: frame.generation,
        bytes: frame.bytes,
        fullRes: frame.fullRes,
        maxDim: frame.maxDim,
        routingReason: frame.routingReason,
        nrPending: frame.nrPending,
        provisional: frame.provisional,
        parseMs,
      });
    }
  } finally {
    ackFrameBody(delivery);
  }
}

export function ensureFrameChannel() {
  if (frameChannel) return Promise.resolve(frameChannel);
  if (subscribing) return subscribing;
  const Channel = tauriCore()?.Channel;
  if (typeof Channel !== 'function') {
    return Promise.reject(
      new Error('Tauri Channel unavailable — the raw frame transport needs the desktop shell.')
    );
  }
  const channel = new Channel();
  channel.onmessage = deliverFrame;
  subscriptionId = null;
  deliveryIndex = 0;
  subscribing = requireInvoke()('subscribe_render_frames', { channel })
    .then((id) => {
      frameChannel = channel;
      subscriptionId = id ?? null;
      subscribing = null;
      channelSubscribed(subscriptionId);
      return channel;
    })
    .catch((error) => {
      subscribing = null;
      throw error;
    });
  return subscribing;
}

function attachListeners() {
  const listen = globalThis.window?.__TAURI__?.event?.listen;
  if (listenersAttached || typeof listen !== 'function') return;
  listenersAttached = true;
  // Events can arrive out of order across emitting threads: one older than
  // the last presented frame describes a pass that is already superseded.
  const stale = (photoId, generation) => photoId !== currentPhotoId || generation < lastGeneration;
  listen('render-session://error', (event) => {
    const { photoId, generation, message, code } = event?.payload || {};
    if (stale(photoId, generation)) return;
    for (const callback of errorCallbacks) callback({ photoId, generation, message, code });
  });
  listen('render-session://refine-start', (event) => {
    const { photoId, generation, region, native } = event?.payload || {};
    if (stale(photoId, generation)) return;
    for (const callback of refineStartCallbacks) {
      callback({ photoId, generation, region: !!region, native: !!native });
    }
  });
  listen('native-preview://presented', (event) => {
    const { photoId, generation, width, height, effective, nrPending, provisional, region, native, baseline } =
      event?.payload || {};
    if (photoId !== currentPhotoId || !(generation > lastGeneration)) return;
    lastGeneration = generation;
    for (const callback of presentedCallbacks) {
      callback({
        photoId,
        generation,
        effective,
        width,
        height,
        nrPending: !!nrPending,
        provisional: !!provisional,
        region: !!region,
        native: !!native,
        baseline: !!baseline
      });
    }
  });
  listen('native-preview://withheld', (event) => {
    const { photoId, generation } = event?.payload || {};
    if (stale(photoId, generation)) return;
    for (const callback of withheldCallbacks) callback({ photoId, generation });
  });
  listen('scope-readout://ready', (event) => {
    if (!currentPhotoId) return;
    for (const callback of scopeReadyCallbacks) callback(event?.payload || {});
  });
}

export function invalidateCurrentPhoto() {
  openRequest += 1;
  currentPhotoId = null;
  lastGeneration = 0;
  settledFrame = null;
  for (const callback of settledFrameCallbacks) callback(null);
  return openRequest;
}

export async function open(path) {
  attachListeners();
  const request = invalidateCurrentPhoto();
  try {
    if (closing) await closing;
    if (request !== openRequest) return null;
    await ensureFrameChannel();
    if (request !== openRequest) return null;
    const metadata = await requireInvoke()('open_render_session', { path });
    if (request !== openRequest || !metadata) return null;
    currentPhotoId = path;
    return metadata;
  } catch (error) {
    if (request !== openRequest) return null;
    throw error;
  }
}

export function close() {
  invalidateCurrentPhoto();
  if (closing) return closing;
  const request = requireInvoke()('close_render_session');
  const settled = request.finally(() => {
    if (closing === settled) closing = null;
  });
  closing = settled;
  return closing;
}

export function set(editState, force = false) {
  return requireInvoke()('set_render_state', { editState, force }).then(() => true).catch((error) => {
    console.warn('[renderSession] set_render_state failed', error);
    return false;
  });
}

export async function loadCameraPreview(path) {
  const payload = await requireInvoke()('load_camera_preview_jpeg', { path });
  const bytes =
    payload instanceof ArrayBuffer ? new Uint8Array(payload) : Uint8Array.from(payload ?? []);
  return bytes.byteLength ? bytes : null;
}

export function onFrame(callback) {
  frameCallbacks.add(callback);
  return () => frameCallbacks.delete(callback);
}

export function onError(callback) {
  errorCallbacks.add(callback);
  return () => errorCallbacks.delete(callback);
}

export function onRefineStart(callback) {
  refineStartCallbacks.add(callback);
  return () => refineStartCallbacks.delete(callback);
}

export function onPresented(callback) {
  presentedCallbacks.add(callback);
  return () => presentedCallbacks.delete(callback);
}

/// A frame the native presenter kept off the screen: the view is unchanged,
/// but the render that produced it is over.
export function onWithheld(callback) {
  withheldCallbacks.add(callback);
  return () => withheldCallbacks.delete(callback);
}

export function onScopeReady(callback) {
  scopeReadyCallbacks.add(callback);
  return () => scopeReadyCallbacks.delete(callback);
}

export function noteSettledFrame(photoId, generation) {
  if (photoId !== currentPhotoId) return;
  settledFrame = { photoId, generation };
  for (const callback of settledFrameCallbacks) callback(settledFrame);
}

export function onSettledFrame(callback) {
  settledFrameCallbacks.add(callback);
  callback(settledFrame);
  return () => settledFrameCallbacks.delete(callback);
}

export function hasScopeDemand() {
  return Object.values(scopeDemand).some(Boolean);
}

export function onScopeDemand(callback) {
  scopeDemandCallbacks.add(callback);
  return () => scopeDemandCallbacks.delete(callback);
}

export function setNativeViewport(viewport) {
  return requireInvoke()('set_native_preview_viewport', { viewport }).catch((error) => {
    console.warn('[renderSession] set_native_preview_viewport failed', error);
  });
}

export function setNativeReference(assetId) {
  return requireInvoke()('set_native_reference', { assetId: assetId || null });
}

export function dropNativeBaseline() {
  return requireInvoke()('drop_native_baseline').catch((error) => {
    console.warn('[renderSession] drop_native_baseline failed', error);
  });
}

export function redrawNativeOverlay() {
  return requireInvoke()('redraw_native_preview_overlay').catch((error) => {
    console.warn('[renderSession] redraw_native_preview_overlay failed', error);
  });
}

export function setNativeOverlayAnimation(active) {
  return requireInvoke()('set_native_preview_overlay_animation', { active }).catch((error) => {
    console.warn('[renderSession] set_native_preview_overlay_animation failed', error);
  });
}

export function prefetchNeighbours(paths) {
  if (!Array.isArray(paths)) return Promise.resolve();
  return requireInvoke()('prefetch_develop_neighbours', { paths }).catch((error) => {
    console.warn('[renderSession] prefetch_develop_neighbours failed', error);
  });
}

export function getCurrentSceneLabel() {
  return requireInvoke()('get_current_scene_label');
}

/// The colour tables that graded the frame on screen, in apply order, as the
/// render published them: `{ photoId, tables: [{ origin, label, source,
/// weight }] }`, or null before the first settled frame of a photo.
export function getActiveColourTables() {
  return requireInvoke()('active_colour_tables');
}

export function takeScopeReadout() {
  if (!hasScopeDemand()) return Promise.resolve(null);
  return requireInvoke()('take_scope_readout');
}

export function setScopeDemand(demand) {
  if (Object.keys(scopeDemand).every((key) => scopeDemand[key] === demand[key])) return Promise.resolve();
  scopeDemand = demand;
  for (const callback of scopeDemandCallbacks) callback(hasScopeDemand());
  return requireInvoke()('set_scope_demand', { demand }).catch((error) => {
    console.warn('[renderSession] set_scope_demand failed', error);
  });
}

export function listLenses() {
  return requireInvoke()('list_lenses');
}

export function setLensOverride(key) {
  return requireInvoke()('set_lens_override', { name: key });
}
