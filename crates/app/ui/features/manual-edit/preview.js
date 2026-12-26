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

import {
  contentIdentity,
  getState,
  setColourTables,
  setDetectedScene,
  setDenoisePending,
  setOpeningPreview,
  subscribe
} from './state.js';
import * as renderSession from './renderSession.js';
import { noteSettledFrame } from './develop-preview-publish.js';
import { showToast } from '../../shared/toast.js';
import { t } from '../../i18n/index.js';
import { setupPreviewZoom } from './preview-zoom.js';
import { displaySize } from './display-size.js';
import { setupNativePreview } from './native-preview.js';
import { createDragFacts, pointerKey } from './drag-facts.js';
import { createCrossfade } from './preview-crossfade.js';
import { cachedFrame, rememberFrame } from './preview-frame-cache.js';
import { claimObjectUrl, releaseObjectUrl, retainObjectUrl } from './preview-object-urls.js';
import {
  cameraPainted,
  frameSample,
  presentProxy,
  redlnxPainted,
  shouldLogFrame
} from './preview-telemetry.js';
import { publishScopes, clearScopes } from './scopes.js';
import { parseScopeReadout } from './scope-readout.js';
import { reportWorking, reportDone, reportError, clearStatus } from '../../shared/status-bus.js';
import { createRefineIndicator } from './refine-indicator.js';
import { setFallbackBaseline } from './compare-fallback.js';

// The camera preview is its own tier so the first RedLnx frame, which arrives
// at a numeric tier, reads as a tier CHANGE and crossfades instead of snapping.
const CAMERA_TIER = 'camera';

export function zoomNeedsExplicitRender(nativeEligible) {
  return nativeEligible === false;
}

export function setupPreview({ imageEl, statusEl, areaEl, ghostEl } = {}) {
  if (!imageEl) return () => {};

  let lastAdjustmentsKey = null;
  let lastPhotoPath = null;
  let lastRenderRevision = null;
  let lastError = null;
  const denoiseWarned = new Set();
  let lastOpeningPhotoPath = null;
  let paintedCameraUrl = null;
  let currentPreviewUrl = null;
  let currentPreviewKey = null;
  let baselinePreviewUrl = null;
  let baselinePreviewKey = null;
  let baselineRequestKey = null;
  let actorShowsBaseline = false;
  let actorCurrentKey = null;
  let actorBaselineKey = null;
  let actorBaselineCandidateKey = null;
  let wasShowingBaseline = false;
  // The native presenter parks the baseline beside the edit: once it holds
  // the current baseline, toggling the view is a redraw, not a render.
  let nativeBaselineKey = null;
  let lastBaselineSentKey = null;
  // Scope drain guard: a read-out is dropped when a newer frame (or a photo
  // swap) superseded it mid-flight.
  let scopeSeq = 0;
  let scopePullFrame = null;
  let scopePullRetries = 0;
  let scopeRetryTimer = null;
  let scopeFrameGeneration = 0;
  let nativeVisible = false;
  let nativeEligible = null;
  let denoiseWaiting = false;
  let denoiseWaitCancelled = false;
  // A released denoise strength is computed inside its frame, which carries
  // no pending flag: the panels show it from the send to the first full frame
  // after the backend took the state.
  let sentDenoiseStrength = null;
  let denoiseAwaited = 'none';
  // The loader outlasts the denoise by this long, so a short inference does
  // not read as a flicker.
  const DENOISE_LOADER_TAIL_MS = 300;
  let denoiseTailTimer = null;
  const dragFacts = createDragFacts();
  const refine = createRefineIndicator({
    working: (key) => reportWorking(t(key), { indeterminate: true }),
    done: (key) => reportDone(t(key)),
    clear: clearStatus
  });
  let zoomFullRes = false;

  const teardownZoom = areaEl
    ? setupPreviewZoom({
        imageEl,
        areaEl,
        onFullResChange: (wanted) => {
          zoomFullRes = wanted;
          const state = getState();
          if (!wanted || !state.adjustments || !zoomNeedsExplicitRender(nativeEligible)) return;
          sendState(state, true);
        }
      })
    : () => {};
  const crossfade = createCrossfade({ imageEl, ghostEl });
  const makeOpaque = () => {
    nativeVisible = false;
    document.body?.classList.remove('native-preview-presented');
    crossfade.restoreDom();
  };
  const teardownNative = setupNativePreview({
    areaEl,
    imageEl,
    onIneligible: makeOpaque,
    onEligibilityChange: (eligible) => {
      nativeEligible = eligible;
      if (!eligible) nativeBaselineKey = null;
      const state = getState();
      syncFallbackBaseline(state);
      if (!eligible && zoomFullRes && state.adjustments) sendState(state, true);
    },
    onBaselineMissing: () => {
      nativeBaselineKey = null;
      requestNativeBaseline(getState(), true);
    },
  });

  function setStatus(text) {
    if (statusEl) statusEl.textContent = text ?? '';
  }

  function paintPreviewUrl(url, tier, onDecoded = null) {
    void crossfade.paint(url, tier ?? null, onDecoded);
  }

  function setCurrentPreviewUrl(url) {
    if (currentPreviewUrl === url) return;
    const outgoing = currentPreviewUrl;
    currentPreviewUrl = retainObjectUrl(url) ?? null;
    releaseObjectUrl(outgoing);
  }

  function setBaselinePreviewUrl(url) {
    if (baselinePreviewUrl === url) return;
    const outgoing = baselinePreviewUrl;
    baselinePreviewUrl = retainObjectUrl(url) ?? null;
    releaseObjectUrl(outgoing);
  }

  function forgetPreviewUrls() {
    setCurrentPreviewUrl(null);
    setBaselinePreviewUrl(null);
    setFallbackBaseline(null);
  }

  // A view that keeps the edit beside the before shows the edit in the image;
  // only the before alone replaces it.
  function showsBeforeAlone(state) {
    return !!state?.showBaseline && state.compareMode === 'full';
  }

  // On the compressed route the split and side-by-side views lay the cached
  // before frame beside or under the edit (`CompareOverlay`).
  function syncFallbackBaseline(state) {
    const composed = nativeEligible !== true && !!state?.showBaseline && !showsBeforeAlone(state);
    setFallbackBaseline(
      composed && state.beforeAdjustments && baselinePreviewKey === baselineKey(state)
        ? baselinePreviewUrl
        : null
    );
  }

  function requestFallbackBaseline(state) {
    if (nativeEligible === true || !state?.showBaseline || showsBeforeAlone(state)) return;
    if (!state.beforeAdjustments || dragFacts.active()) return;
    const key = baselineKey(state);
    if (baselinePreviewKey === key || baselineRequestKey === key) return;
    sendState(state, false, true);
  }

  // Renders the baseline only on request (`requestNativeBaseline`,
  // `requestFallbackBaseline`) or when the compressed route shows the before
  // alone.
  function sendState(state, fullRes = zoomFullRes && !dragFacts.active(), asBaseline = false, force = false) {
    const baseline =
      !!state.beforeAdjustments &&
      (asBaseline || (showsBeforeAlone(state) && nativeEligible !== true));
    const editState = buildEditState(state, fullRes, baseline);
    const signature = JSON.stringify([state.photoPath, editState]);
    actorShowsBaseline = baseline;
    actorCurrentKey = baseline ? null : currentKey(state);
    actorBaselineKey = baseline ? baselineKey(state) : null;
    actorBaselineCandidateKey =
      !baseline && adjustmentsMatchBaseline(state) ? baselineKey(state) : null;
    // A newer request supersedes a baseline still in flight.
    baselineRequestKey = baseline ? actorBaselineKey : null;
    if (baseline) lastBaselineSentKey = actorBaselineKey;
    if (!force && signature === lastDeliveredSignature) {
      pendingEditState = null;
      return;
    }
    cancelDenoiseWait();
    setStatus('Rendering preview…');
    if (fullRes) refine.request();
    pendingEditState = { editState, signature, force };
    // Explicit requests (full-res, gesture release, mode change) must not wait
    // for a scheduled frame; only a live gesture is coalesced to the next one.
    if (fullRes || !dragFacts.active()) flushRender();
    else scheduleRender();
  }

  function requestNativeBaseline(state, force = false) {
    if (!state?.showBaseline || !state.beforeAdjustments || nativeEligible !== true) return;
    const key = baselineKey(state);
    if ((!force && (nativeBaselineKey === key || baselineRequestKey === key)) || dragFacts.active()) return;
    sendState(state, false, true, force);
  }

  // The before is the photo's adjustments alone: the backend leaves the
  // global look off it.
  function buildEditState(state, fullRes, baseline) {
    return {
      adjustments: baseline ? state.beforeAdjustments : state.adjustments,
      lookVersion: baseline ? 0 : state.lookVersion || 0,
      activeLookPack: baseline ? null : state.activeLookPack || null,
      // Display CM is a session control read at send time (it never varies
      // mid-drag).
      displayCm: !!state.displayCm,
      denoiseStrength: (baseline ? state.beforeAdjustments : state.adjustments)?.ai_denoise?.enabled
        ? Number((baseline ? state.beforeAdjustments : state.adjustments)?.ai_denoise?.strength) || 0 : 0,
      lrSeamV1: !!state.lrSeamV1,
      baselineHold: baseline,
      cropTool: !!state.cropTool,
      cropWindow: state.cropWindow,
      drag: dragFacts.field(),
      fullRes,
      refineEligible: state.saveState === 'dirty' && !state.cropTool
    };
  }

  // Latest-wins slot: a fast drag renders the newest value, not every sample.
  // Saves, undo steps and destructive actions never pass through it.
  let pendingEditState = null;
  let publishFrame = null;
  let lastDeliveredSignature = null;

  function flushRender() {
    if (publishFrame !== null) {
      if (typeof cancelAnimationFrame === 'function') cancelAnimationFrame(publishFrame);
      publishFrame = null;
    }
    if (!pendingEditState) return;
    const { editState, signature, force } = pendingEditState;
    pendingEditState = null;
    lastDeliveredSignature = signature;
    const settles = !editState.baselineHold && !editState.drag;
    const denoiseChange = settles && editState.denoiseStrength > 0 && editState.denoiseStrength !== sentDenoiseStrength;
    if (settles) sentDenoiseStrength = editState.denoiseStrength;
    if (denoiseChange) {
      denoiseAwaited = 'sent';
      showDenoisePending(true);
    }
    void renderSession.set(editState, force).then((sent) => {
      if (!sent && lastDeliveredSignature === signature) lastDeliveredSignature = null;
      if (!denoiseChange || denoiseAwaited !== 'sent') return;
      denoiseAwaited = sent ? 'accepted' : 'none';
      if (!sent) showDenoisePending(false);
    });
  }

  function scheduleRender() {
    if (publishFrame !== null) return;
    if (typeof requestAnimationFrame !== 'function') {
      flushRender();
      return;
    }
    publishFrame = requestAnimationFrame(() => {
      publishFrame = null;
      flushRender();
    });
  }

  // A photo swap, a variant adoption, a close or a teardown must not let a
  // snapshot built for the previous session reach the new one.
  function cancelRender() {
    if (publishFrame !== null) {
      if (typeof cancelAnimationFrame === 'function') cancelAnimationFrame(publishFrame);
      publishFrame = null;
    }
    pendingEditState = null;
    lastDeliveredSignature = null;
  }

  const offRefineStart = renderSession.onRefineStart(({ generation, region, native }) => {
    refine.start({ generation, region, native });
  });

  // The frame claims the blob url; every slot keeping it (current, baseline,
  // cache, crossfade) retains its own, so an unkept frame is revoked at release.
  const offFrame = renderSession.onFrame(
    ({ photoId, generation, bytes, fullRes, maxDim, routingReason, nrPending, provisional, parseMs }) => {
      makeOpaque();
      settleDenoisePending(nrPending, provisional);
      if (holdForDenoise(nrPending)) return;
      const _r0 = performance.now();
      const state = getState();
      const url = claimObjectUrl(bytes);
      const urlMs = performance.now() - _r0;
      let painted = false;
      const sampleFrame = shouldLogFrame();
      const report = (decodeMs) => {
        if (sampleFrame) {
          frameSample({
            photoId,
            generation,
            fullRes,
            byteLength: bytes.byteLength,
            parseMs: parseMs ?? 0,
            urlMs,
            decodeMs,
            painted
          });
          presentProxy(generation);
        }
        if (painted && getState().photoPath === photoId && imageEl.src === url) {
          redlnxPainted();
        }
      };
      if (actorShowsBaseline) {
        if (!fullRes && !provisional) {
          setBaselinePreviewUrl(url);
          baselinePreviewKey = actorBaselineKey;
          baselineRequestKey = null;
        }
        if (showsBeforeAlone(state) && baselinePreviewKey === baselineKey(state)) {
          paintPreviewUrl(url, null, report);
          painted = true;
        }
        syncFallbackBaseline(state);
      } else {
        setCurrentPreviewUrl(url);
        currentPreviewKey = actorCurrentKey;
        if (actorBaselineCandidateKey) {
          setBaselinePreviewUrl(url);
          baselinePreviewKey = actorBaselineCandidateKey;
        }
        if (!showsBeforeAlone(state)) {
          paintPreviewUrl(url, maxDim, report);
          painted = true;
        }
        if (!fullRes && !provisional) {
          rememberFrame(state.photoPath, {
            key: actorCurrentKey,
            maxDim,
            url,
            bytes: bytes.byteLength
          });
        }
      }
      if (!provisional && !fullRes) setStatus('');
      // A before an edit superseded is asked again once the edit is shown.
      if (!actorShowsBaseline && !provisional) requestFallbackBaseline(state);
      refine.settle({ generation, native: fullRes, provisional });
      lastError = null;
      if (painted && state.openingPreviewPath === photoId) {
        paintedCameraUrl = null;
        setOpeningPreview(null);
      }
      if (!painted) report(0);
      releaseObjectUrl(url);
      // Every settled frame, full-res included: the tables describe the pixels
      // on screen.
      if (!provisional && painted) refreshColourTables();
      if (!provisional && painted) scopesForFrame(generation);
      if (provisional || fullRes || !painted) return;
      renderSession
        .getCurrentSceneLabel()
        .then((scene) => setDetectedScene(scene))
        .catch(() => {});
    }
  );

  const offPresented = renderSession.onPresented(({ photoId, generation, width, height, nrPending, provisional, region, native, baseline }) => {
    const state = getState();
    if (state.photoPath !== photoId || nativeEligible === false) return;
    if (baseline) {
      nativeBaselineKey = lastBaselineSentKey;
      baselineRequestKey = null;
      setStatus('');
      refine.settle({ generation, region, native, provisional });
      return;
    }
    settleDenoisePending(nrPending, provisional);
    if (holdForDenoise(nrPending)) return;
    const frameWidth = width || state.captureMetadata?.display_width || state.width;
    const frameHeight = height || state.captureMetadata?.display_height || state.height;
    if (frameWidth > 0 && frameHeight > 0) {
      const crop = state.adjustments?.transform?.crop;
      const [left, , right] = state.cropWindow ?? [0, 0, 1, 1];
      const cropWidth = !state.cropTool && crop?.enabled ? (crop.right ?? 1) - (crop.left ?? 0) : right - left;
      const nativeWidth = displaySize(state).width || frameWidth;
      const geometryWidth = Math.max(1, Math.round(nativeWidth * cropWidth));
      const geometryHeight = geometryWidth * frameHeight / frameWidth;
      const geometrySrc = `data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" width="${geometryWidth}" height="${geometryHeight}"/>`;
      if (imageEl.src !== geometrySrc) imageEl.src = geometrySrc;
    }
    if (!nativeVisible) {
      nativeVisible = true;
      document.body?.classList.add('native-preview-presented');
      void crossfade.revealNative();
    }
    if (!provisional) refreshColourTables();
    if (!provisional) scopesForFrame(generation);
    if (!provisional) setStatus('');
    refine.settle({ generation, region, native, provisional });
    lastError = null;
    if (state.openingPreviewPath === photoId) {
      paintedCameraUrl = null;
      setOpeningPreview(null);
    }
    redlnxPainted();
    // A split whose baseline render an edit superseded asks again once the
    // edit is on screen.
    if (!provisional) requestNativeBaseline(state);
  });
  /// Both transports ask: the readout describes the composed stack, not the
  /// bytes.
  function refreshColourTables() {
    const { photoPath, activeVariantId } = getState();
    noteSettledFrame(photoPath, activeVariantId);
    renderSession
      .getActiveColourTables()
      .then((readout) => setColourTables(readout))
      .catch(() => {});
  }

  const offScopeReady = renderSession.onScopeReady(() => queueScopeReadout());
  const offScopeDemand = renderSession.onScopeDemand((wanted) => {
    if (wanted) queueScopeReadout(4);
    else cancelScopeReadout();
  });
  // A withheld pass is over though nothing reached the screen: its status
  // goes with it instead of waiting for the next edit.
  const offWithheld = renderSession.onWithheld(({ generation }) => {
    settleDenoisePending(false, false);
    setStatus('');
    refine.settle({ generation });
  });

  const offError = renderSession.onError(({ photoId, generation, code, message: detail }) => {
    console.warn(`[render] error gen=${generation}: ${detail}`);
    denoiseAwaited = 'none';
    showDenoisePending(false);
    const message = code ? t(`manualEdit.${code}`) : detail;
    // The denoise failure rides on a delivered frame, whose presentation
    // clears lastError, so every rebuild of the photo would toast it again.
    const toldForPhoto = code === 'aiDenoiseUnavailable' && denoiseWarned.has(photoId);
    if (code === 'aiDenoiseUnavailable') denoiseWarned.add(photoId);
    if (message !== lastError && !toldForPhoto) {
      showToast(message, 'error');
      lastError = message;
    }
    if (refine.fail()) reportError(message);
    setStatus(message);
  });

  // A gesture opens on slider pointerdown or `redlnx:develop-drag`; pointerup,
  // cancel, capture loss and blur close it (one left open pins the interactive
  // tier). Only the facts reach the backend; the tier is its policy.
  function onPointerDown(e) {
    if (e.target && e.target.matches?.('input[type="range"]')) {
      dragFacts.begin(pointerKey(e), e.target.dataset?.field || '');
    }
  }
  function endGesture(closed) {
    if (!closed) return;
    const state = getState();
    if (!state.adjustments) return;
    sendState(state);
  }
  function onPointerUpOrCancel(e) {
    const key = pointerKey(e);
    // Overlay gestures publish their own close after committing their
    // geometry; the capture-phase pointerup arrives before that commit and
    // would submit a stale render.
    if (dragFacts.declared(key)) return;
    endGesture(dragFacts.end(key));
  }
  function onWindowBlur() {
    endGesture(dragFacts.endAll());
  }
  function onDeclaredDrag(e) {
    const { active, field, pointerId, render = true } = e.detail || {};
    if (active) {
      dragFacts.begin(pointerId ?? 'pointer', field, true);
    }
    else {
      const closed = dragFacts.end(pointerId ?? 'pointer');
      if (render) endGesture(closed);
      else if (closed && !dragFacts.active()) {
        queueScopeReadout(4);
      }
    }
  }
  document.addEventListener('pointerdown', onPointerDown, true);
  document.addEventListener('pointerup', onPointerUpOrCancel, true);
  document.addEventListener('pointercancel', onPointerUpOrCancel, true);
  document.addEventListener('lostpointercapture', onPointerUpOrCancel, true);
  window.addEventListener('blur', onWindowBlur);
  window.addEventListener('redlnx:develop-drag', onDeclaredDrag);

  // Denoise runs at sensor resolution (~3 s measured) and the frame before it
  // has the wrong grain, so a photo's first paint waits for the settled frame
  // behind the camera preview. Any user input cancels the wait.
  function holdForDenoise(nrPending) {
    if (!nrPending || nativeVisible || currentPreviewUrl || denoiseWaitCancelled) {
      if (denoiseWaiting) {
        denoiseWaiting = false;
        clearStatus();
      }
      return false;
    }
    if (!denoiseWaiting) {
      denoiseWaiting = true;
      reportWorking(t('manualEdit.zoom.denoising'), { indeterminate: true });
    }
    return true;
  }

  function showDenoisePending(pending) {
    clearTimeout(denoiseTailTimer);
    denoiseTailTimer = null;
    if (pending || !getState().denoisePending) {
      setDenoisePending(pending);
      return;
    }
    denoiseTailTimer = setTimeout(() => {
      denoiseTailTimer = null;
      setDenoisePending(false);
    }, DENOISE_LOADER_TAIL_MS);
  }

  function settleDenoisePending(nrPending, provisional) {
    if (denoiseAwaited === 'sent' || (denoiseAwaited === 'accepted' && provisional)) return;
    denoiseAwaited = 'none';
    showDenoisePending(nrPending);
  }

  function cancelDenoiseWait() {
    denoiseWaitCancelled = true;
    if (denoiseWaiting) {
      denoiseWaiting = false;
      clearStatus();
    }
  }

  function scopesForFrame(generation) {
    scopeFrameGeneration = generation;
    if (!dragFacts.active() && !actorShowsBaseline) {
      renderSession.noteSettledFrame(getState().photoPath, generation);
    }
    queueScopeReadout(4);
  }

  // Publish the frame's Rust-binned buckets to Scopes and the tone-curve
  // background. `mySeq` drops a superseded frame's; best-effort.
  function readOutScopes(retries = 0) {
    if (!renderSession.hasScopeDemand()) return;
    const mySeq = ++scopeSeq;
    void renderSession
      .takeScopeReadout()
      .then((body) => {
        if (mySeq !== scopeSeq || !renderSession.hasScopeDemand()) return;
        const readout = parseScopeReadout(body);
        if (readout && readout.generation >= scopeFrameGeneration) {
          publishScopes({ ...readout, photoId: getState().photoPath, dragging: dragFacts.active() });
        } else if (retries > 0) {
          scopeRetryTimer = setTimeout(() => {
            scopeRetryTimer = null;
            queueScopeReadout(retries - 1);
          }, 16);
        }
      })
      .catch((err) => console.warn('[scopes] read-out failed', err));
  }

  // The crop tool's canvas is not the photo: the scopes keep the last reading.
  function queueScopeReadout(retries = 0) {
    if (!renderSession.hasScopeDemand() || getState().cropTool) return;
    if (scopeRetryTimer !== null) {
      clearTimeout(scopeRetryTimer);
      scopeRetryTimer = null;
    }
    if (typeof requestAnimationFrame !== 'function') {
      readOutScopes(retries);
      return;
    }
    scopePullRetries = Math.max(scopePullRetries, retries);
    if (scopePullFrame !== null) return;
    scopePullFrame = requestAnimationFrame(() => {
      scopePullFrame = null;
      const queuedRetries = scopePullRetries;
      scopePullRetries = 0;
      readOutScopes(queuedRetries);
    });
  }

  function cancelScopeReadout() {
    scopeSeq++;
    scopeFrameGeneration = 0;
    scopePullRetries = 0;
    if (scopeRetryTimer !== null) {
      clearTimeout(scopeRetryTimer);
      scopeRetryTimer = null;
    }
    if (scopePullFrame !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(scopePullFrame);
      scopePullFrame = null;
    }
  }

  // Change-detection key: content identity of photo, adjustments and render
  // controls. A revision counter cannot replace it: undo restores old content.
  function controlsKey(state) {
    return [
      state.lookVersion,
      state.displayCm,
      state.activeLookPack,
      state.lrSeamV1,
      state.cropTool,
      state.cropWindow,
    ].join('\u0000');
  }

  function currentKey(state) {
    return [
      state.photoPath,
      contentIdentity(renderAdjustments(state.adjustments, state.cropTool)),
      controlsKey(state),
    ].join('\u0000');
  }

  // The before renders without the style controls, so they do not key it.
  function baselineKey(state) {
    return [
      state.photoPath,
      contentIdentity(renderAdjustments(state.beforeAdjustments, state.cropTool)),
      state.displayCm,
      state.lrSeamV1,
      state.cropTool,
    ].join('\u0000');
  }

  let cropNeutralSource = null;
  let cropNeutralAdjustments = null;

  function renderAdjustments(adjustments, cropTool) {
    if (!cropTool || !adjustments?.transform?.crop) return adjustments;
    if (cropNeutralSource !== adjustments) {
      cropNeutralSource = adjustments;
      cropNeutralAdjustments = {
        ...adjustments,
        transform: {
          ...adjustments.transform,
          crop: {
            ...adjustments.transform.crop,
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
            enabled: true,
            constrain_to_image: false,
          },
        },
      };
    }
    return cropNeutralAdjustments;
  }

  // An edit frame stands for the before only when nothing styles it beyond
  // the adjustments.
  function adjustmentsMatchBaseline(state) {
    const unstyled = !state.styleLook;
    return unstyled && contentIdentity(state.adjustments) === contentIdentity(state.beforeAdjustments);
  }

  function paintCameraPreview(state) {
    const url = state.openingPreviewUrl;
    if (!url || url === paintedCameraUrl) return;
    if (state.openingPreviewPath !== state.openingPhotoPath) return;
    paintedCameraUrl = url;
    paintPreviewUrl(url, CAMERA_TIER, () => {
      // A queued image is not a painted image: decode may finish after the
      // developed frame has already replaced this camera JPEG.
      if (paintedCameraUrl === url && imageEl.src === url) cameraPainted();
    });
  }

  const unsub = subscribe((state) => {
    if (state.openingPhotoPath) {
      if (state.openingPhotoPath !== lastOpeningPhotoPath) {
        lastOpeningPhotoPath = state.openingPhotoPath;
        lastAdjustmentsKey = null;
        lastPhotoPath = null;
        lastRenderRevision = null;
        paintedCameraUrl = null;
        cancelRender();
        forgetPreviewUrls();
        currentPreviewKey = null;
        baselinePreviewKey = null;
        baselineRequestKey = null;
        actorShowsBaseline = false;
        actorCurrentKey = null;
        actorBaselineKey = null;
        actorBaselineCandidateKey = null;
        wasShowingBaseline = false;
        nativeBaselineKey = null;
        cancelScopeReadout();
        clearScopes();
        makeOpaque();
        crossfade.clear();
      }
      paintCameraPreview(state);
      return;
    }
    lastOpeningPhotoPath = null;
    if (!state.adjustments) {
      lastAdjustmentsKey = null;
      lastPhotoPath = null;
      lastRenderRevision = null;
      cancelRender();
      // Drop the old photo's scopes (and supersede any in-flight analysis).
      cancelScopeReadout();
      clearScopes();
      return;
    }

    // Track photo changes so `Reset to XMP` etc. re-publish immediately.
    const photoChanged = state.photoPath !== lastPhotoPath;
    if (photoChanged) {
      lastPhotoPath = state.photoPath;
      cancelRender();
      forgetPreviewUrls();
      currentPreviewKey = null;
      baselinePreviewKey = null;
      baselineRequestKey = null;
      actorShowsBaseline = false;
      actorCurrentKey = null;
      actorBaselineKey = null;
      actorBaselineCandidateKey = null;
      wasShowingBaseline = false;
      nativeBaselineKey = null;
      denoiseWaiting = false;
      denoiseWaitCancelled = false;
      sentDenoiseStrength = null;
      denoiseAwaited = 'none';
      clearTimeout(denoiseTailTimer);
      denoiseTailTimer = null;
      refine.reset();
      cancelScopeReadout();
      clearScopes();
      // A reset would drop the camera tier and its paint, so the first frame
      // would snap instead of fading.
      const showingCameraPreview =
        !!state.openingPreviewUrl && state.openingPreviewPath === state.photoPath;
      if (!showingCameraPreview) crossfade.reset();
      const remembered = cachedFrame(state.photoPath);
      if (remembered && remembered.key === currentKey(state)) {
        setCurrentPreviewUrl(remembered.url);
        currentPreviewKey = remembered.key;
        paintPreviewUrl(remembered.url, remembered.maxDim);
      }
    }

    // A notify that cannot move the renderer (save state, loading flags, scene
    // read-out, lens provenance) stops here; the store decides relevance.
    if (state.renderRevision === lastRenderRevision) return;
    lastRenderRevision = state.renderRevision;

    const adjKey = currentKey(state);
    const beforeKey = baselineKey(state);
    if (baselinePreviewKey !== beforeKey) {
      setBaselinePreviewUrl(null);
      baselinePreviewKey = null;
      if (nativeEligible !== true) baselineRequestKey = null;
    }
    // A before that changed while the view was off must not flash the old
    // one when the view comes back, so the presenter forgets it.
    if (nativeEligible === true && nativeBaselineKey && nativeBaselineKey !== beforeKey) {
      nativeBaselineKey = null;
      void renderSession.dropNativeBaseline();
    }
    if (
      !baselinePreviewUrl &&
      currentPreviewUrl &&
      currentPreviewKey === adjKey &&
      adjustmentsMatchBaseline(state)
    ) {
      setBaselinePreviewUrl(currentPreviewUrl);
      baselinePreviewKey = beforeKey;
    }

    syncFallbackBaseline(state);
    if (state.showBaseline && nativeEligible === true) {
      requestNativeBaseline(state);
      // The composed views keep the edit live; the full view shows the
      // baseline only.
      if (showsBeforeAlone(state)) return;
    } else if (state.showBaseline && !showsBeforeAlone(state)) {
      requestFallbackBaseline(state);
    } else if (state.showBaseline) {
      wasShowingBaseline = true;
      if (baselinePreviewUrl && baselinePreviewKey === beforeKey) {
        paintPreviewUrl(baselinePreviewUrl);
        setStatus('');
        return;
      }
      if (baselineRequestKey === beforeKey && actorShowsBaseline) return;
      sendState(state);
      return;
    }

    // Natively the edit stayed parked beside the baseline: nothing to repaint.
    if (wasShowingBaseline && !showsBeforeAlone(state)) {
      wasShowingBaseline = false;
      if (nativeEligible !== true) {
        if (currentPreviewUrl && currentPreviewKey === adjKey) {
          paintPreviewUrl(currentPreviewUrl);
          setStatus('');
        } else {
          lastAdjustmentsKey = null;
        }
      }
    }

    if (!photoChanged && adjKey === lastAdjustmentsKey) return;
    lastAdjustmentsKey = adjKey;
    sendState(state);
  });

  return () => {
    unsub();
    cancelRender();
    makeOpaque();
    teardownNative();
    crossfade.clear();
    forgetPreviewUrls();
    paintedCameraUrl = null;
    offFrame();
    offError();
    offRefineStart();
    refine.reset();
    offPresented();
    offScopeReady();
    offScopeDemand();
    offWithheld();
    cancelScopeReadout();
    document.removeEventListener('pointerdown', onPointerDown, true);
    document.removeEventListener('pointerup', onPointerUpOrCancel, true);
    document.removeEventListener('pointercancel', onPointerUpOrCancel, true);
    document.removeEventListener('lostpointercapture', onPointerUpOrCancel, true);
    window.removeEventListener('blur', onWindowBlur);
    window.removeEventListener('redlnx:develop-drag', onDeclaredDrag);
    teardownZoom();
  };
}
