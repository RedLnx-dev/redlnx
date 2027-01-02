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

import { basename, extension } from '../../shared/path.js';
import { showToast } from '../../shared/toast.js';
import { t } from '../../i18n/index.js';
import { invoke, listen } from '../../core/tauri.js';
import { recordResume } from '../home-resume.js';
import {
  adoptPhoto,
  beginPhotoOpen,
  getState,
  reset,
  setError,
  setLoading,
  setOpeningPreview,
  setPhotoVariants
} from './state.js';
import { listPhotoVariants } from './api.js';
import { userMessage } from '../../shared/user-error.js';
import { startDevelopAutosaveFlush } from './autosave.js';
import { createCameraPreviewQueue } from './camera-preview-queue.js';
import { claimObjectUrl, releaseObjectUrl } from './preview-object-urls.js';
import { beginOpen, cameraPreviewResolved } from './preview-telemetry.js';
import * as renderSession from './renderSession.js';

const RAW_EXTENSIONS = [
  'cr2', 'cr3', 'nef', 'nrw', 'arw', 'dng', 'raf', 'orf',
  'rw2', 'pef', 'x3f', 'erf', 'mos', 'iiq', '3fr', 'rwl', 'kdc', 'srw',
  'jpg', 'jpeg', 'png', 'tif', 'tiff', 'webp', 'heic', 'heif', 'avif', 'jxl'
];

let openRequest = 0;
let manualSectionActive =
  document
    .getElementById('section-manual-edit-svelte')
    ?.classList.contains('active') ?? false;

const cameraQueue = createCameraPreviewQueue((path) => renderSession.loadCameraPreview(path));

// The camera's own JPEG, awaited before the decode/session work: run
// concurrently it lands about when the decode finishes, leaving the viewer
// blank until then (measured). A RAW without one is normal: no toast, no
// error, the render just starts.
async function paintCameraPreview(path, request) {
  const requestedAt = performance.now();
  const { bytes, superseded, error } = await cameraQueue.request(path);
  if (error) {
    console.warn('[manual-edit] camera preview unavailable for this file', error);
  }
  const requestMs = performance.now() - requestedAt;
  if (superseded || request !== openRequest) return;
  const queue = cameraQueue.counters();
  if (!bytes) {
    cameraPreviewResolved({ available: false, byteLength: 0, requestMs, urlMs: 0, queue });
    return;
  }
  const urlStartedAt = performance.now();
  const url = claimObjectUrl(bytes);
  const urlMs = performance.now() - urlStartedAt;
  if (request !== openRequest) {
    releaseObjectUrl(url);
    return;
  }
  setOpeningPreview(url, path);
  releaseObjectUrl(url);
  cameraPreviewResolved({
    available: true,
    byteLength: bytes.byteLength,
    requestMs,
    urlMs,
    queue,
  });
}

/// A virtual copy opened from another photo: its own settings, read before the
/// photo is adopted, so the first render is the copy and not its master. On
/// any failure the master opens as before and the variants panel catches up.
async function variantPayload(payload, variantId) {
  if (!variantId) return { payload, variants: null };
  try {
    const variants = await listPhotoVariants();
    const variant = variants.find((row) => row.variantId === variantId);
    if (!variant?.adjustments) return { payload, variants: null };
    return { payload: { ...payload, adjustments: variant.adjustments }, variants };
  } catch (error) {
    console.warn('[manual-edit] virtual copy settings unavailable; opening the master', error);
    return { payload, variants: null };
  }
}

// Closes the notice of an unreadable sidecar, which speaks of the open photo.
let dismissUnreadable = null;

function clearUnreadableNotice() {
  dismissUnreadable?.();
  dismissUnreadable = null;
}

async function openPhoto(rawPath, variantId = null) {
  const path = normalisePath(rawPath);
  if (!path) return;
  const request = ++openRequest;
  movedWhileAway = null;
  clearUnreadableNotice();
  startDevelopAutosaveFlush();
  recordResume({ kind: 'develop', path, name: basename(path) });
  beginOpen(path);
  renderSession.invalidateCurrentPhoto();
  beginPhotoOpen(path);

  try {
    await renderSession.ensureFrameChannel();
    if (request !== openRequest) return;
    await paintCameraPreview(path, request);
    if (request !== openRequest) return;
    const opened = await renderSession.open(path);
    if (request !== openRequest || !opened) return;
    const { payload, variants } = await variantPayload(opened, variantId);
    if (request !== openRequest) return;
    adoptPhoto(payload);
    if (variants) setPhotoVariants(variants, variantId, false);
    if (payload.xmp_load_error) {
      console.warn('[manual-edit] XMP sidecar unreadable', payload.xmp_load_error);
      dismissUnreadable = showToast(t('manualEdit.toast.xmpUnreadable'), 'error', { persistent: true });
    }
  } catch (err) {
    if (request !== openRequest) return;
    setError(String(err));
    const message = String(err).includes('RAW_TWIN_SIDECAR')
      ? t('manualEdit.toast.rawTwin')
      : String(err).includes('NIKON_HIGH_EFFICIENCY')
        ? t('manualEdit.toast.nikonHighEfficiency')
        : userMessage(err, t('manualEdit.toast.openFailed'), 'open');
    showToast(message, 'error');
    reset();
  } finally {
    if (request === openRequest) setLoading(false);
  }
}

window.addEventListener('redlnx:develop-photo', (event) => {
  const path = normalisePath(event?.detail?.path);
  if (path) void openPhoto(path, event?.detail?.variantId || null);
});

// The open a leave closed the session of: on the way back the photo reopens,
// unless another photo was asked for meanwhile. Without a session every edit
// after the return fails.
let closedOnLeave = null;

// The open photo's file was renamed or moved: the session reads and saves by
// path, so the photo opens again where it is now, or on the way back.
let movedWhileAway = null;
window.addEventListener('redlnx:photos-moved', (event) => {
  const { photoPath, activeVariantId } = getState();
  const path = photoPath && event.detail.pathNow(movedWhileAway ?? photoPath);
  if (!path) return;
  if (manualSectionActive) {
    void openPhoto(path, activeVariantId);
    return;
  }
  movedWhileAway = path;
  recordResume({ kind: 'develop', path, name: basename(path) });
});

// An outside editor saved over the open photo. Away from Develop the session
// is closed, and the way back reads the file again.
window.addEventListener('redlnx:photo-file-saved', (event) => {
  const { photoPath, activeVariantId } = getState();
  if (manualSectionActive && photoPath === event.detail.path) void openPhoto(photoPath, activeVariantId);
});

window.addEventListener('redlnx:section-changed', (event) => {
  // Mood is the same panel: moving between the two keeps the session.
  const active = ['manual-edit-svelte', 'mood'].includes(event.detail?.section);
  if (active) {
    if (!manualSectionActive && closedOnLeave === openRequest) {
      const { photoPath, activeVariantId } = getState();
      if (photoPath) void openPhoto(movedWhileAway ?? photoPath, activeVariantId);
    }
    closedOnLeave = null;
    manualSectionActive = true;
    return;
  }
  if (!manualSectionActive) return;
  manualSectionActive = false;
  closedOnLeave = openRequest;
  clearUnreadableNotice();
  void renderSession.close().catch((error) => {
    console.warn('[manual-edit] render session did not close after leaving Develop', error);
  });
});

// Past the GPU resets the driver allows, the render stays on the CPU until
// the app restarts: said once, with the restart.
if (typeof listen === 'function') {
  listen('render-on-cpu', () => {
    showToast(t('manualEdit.toast.renderOnCpu'), 'warning', {
      persistent: true,
      action: t('settings.runtimeRestartNow'),
      onaction: () => invoke('restart_app').catch((error) => showToast(String(error), 'error', { persistent: true })),
    });
  });
}

if (typeof listen === 'function') {
  listen('tauri://drag-drop', (event) => {
    const root = document.getElementById('manual-edit-svelte-root');
    if (!root || root.offsetParent === null) return;
    // A LUT, a look document, a preset or a folder of them is the styles
    // pane's to take, a colour profile the soft proof's: not photos.
    const paths = (event?.payload?.paths || []).filter((path) => {
      const kind = extension(path);
      return kind && !['cube', 'json', 'xmp', 'lrtemplate', 'redlnxstyle', 'icc', 'icm'].includes(kind);
    });
    if (!paths.length) return;
    if (paths.length > 1) {
      showToast(t('manualEdit.dropFirstOfMany', { count: paths.length }), 'info');
    }
    void openPhoto(paths[0]);
  });
}

function normalisePath(path) {
  if (!path) return null;
  if (typeof path === 'string') return path;
  if (typeof path === 'object' && typeof path.path === 'string') return path.path;
  console.warn('[manual-edit] unexpected dialog payload shape', path);
  return null;
}

export async function openPhotoFromDialog() {
  const tauri = window.__TAURI__;
  if (!tauri?.dialog?.open) {
    showToast('Tauri dialog plugin unavailable', 'error');
    return;
  }
  try {
    const path = await tauri.dialog.open({
      multiple: false,
      directory: false,
      filters: [{ name: t('manualEdit.openPhotos'), extensions: RAW_EXTENSIONS }]
    });
    if (path) await openPhoto(path);
  } catch (err) {
    showToast(String(err), 'error');
  }
}
