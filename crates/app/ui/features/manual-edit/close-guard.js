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

import { invoke } from '../../core/tauri.js';
import { t } from '../../i18n/index.js';
import { showToast } from '../../shared/toast.js';

export const CLOSE_BLOCKED_EVENT = 'redlnx:develop-close-blocked';
export const CLOSE_RESOLVED_EVENT = 'redlnx:develop-close-resolved';

const CLOSE_FLUSH_TIMEOUT_MS = 15000;
const CLOSE_FLUSH_ATTEMPTS = 2;

let controller = null;
let onError = () => {};
let appWindow = null;
let unlistenClose = null;
let flushing = false;
let discarding = false;
// Other places that hold what the user typed: { hasPending, flush }.
const writers = new Set();

/// Has the window wait for `writer` before it closes, until the returned
/// function is called.
export function guardClose(writer) {
  writers.add(writer);
  return () => writers.delete(writer);
}

const hasPending = () => controller.hasPending() || [...writers].some((writer) => writer.hasPending());

function withTimeout(promise, timeoutMs, message) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(message)), timeoutMs);
    Promise.resolve(promise)
      .then(resolve, reject)
      .finally(() => clearTimeout(timer));
  });
}

async function attemptFlush() {
  controller.releaseGestures();
  try {
    await withTimeout(
      Promise.all([controller.flush(), ...[...writers].map((writer) => writer.flush())]),
      CLOSE_FLUSH_TIMEOUT_MS,
      t('manualEdit.autosave.closeTimeout'),
    );
  } catch (error) {
    return error;
  }
  return hasPending() ? new Error(t('manualEdit.autosave.closeStillPending')) : null;
}

async function flushPending() {
  let failure = null;
  for (let attempt = 0; attempt < CLOSE_FLUSH_ATTEMPTS; attempt += 1) {
    failure = await attemptFlush();
    if (!failure) return null;
  }
  return failure;
}

function announceBlocked(failure) {
  onError(failure);
  window.dispatchEvent(
    new CustomEvent(CLOSE_BLOCKED_EVENT, { detail: { error: String(failure?.message || failure) } }),
  );
}

function announceResolved() {
  window.dispatchEvent(new CustomEvent(CLOSE_RESOLVED_EVENT));
}

async function releaseWindow() {
  try {
    await unlistenClose?.();
  } catch (_) {
    void 0;
  }
  unlistenClose = null;
  try {
    if (typeof appWindow.destroy === 'function') {
      await appWindow.destroy();
      return;
    }
  } catch (_) {
    void 0;
  }
  try {
    await appWindow.close();
  } catch (_) {
    void 0;
  }
}

async function drainThenClose() {
  flushing = true;
  // The page answers from here on, by closing or by asking the user.
  void invoke?.('hold_window_close').catch(() => {});
  showToast(t('manualEdit.autosave.saving'), 'info');
  try {
    const failure = await flushPending();
    if (failure) {
      announceBlocked(failure);
      return;
    }
    announceResolved();
    await releaseWindow();
  } catch (error) {
    announceBlocked(error);
  } finally {
    flushing = false;
  }
}

export async function retryDevelopCloseFlush() {
  if (flushing || !controller) return;
  await drainThenClose();
}

export async function discardDevelopChangesAndClose() {
  if (!controller) return;
  discarding = true;
  announceResolved();
  await releaseWindow();
}

export async function installDevelopCloseGuard(deps) {
  controller = deps.controller;
  onError = deps.onError;
  const windowApi = window.__TAURI__?.window;
  const getter = windowApi?.getCurrentWindow || windowApi?.getCurrent;
  appWindow = typeof getter === 'function' ? getter() : null;
  if (typeof appWindow?.onCloseRequested !== 'function') return;
  unlistenClose = await appWindow.onCloseRequested(async (event) => {
    if (discarding) return;
    if (flushing) {
      event.preventDefault();
      return;
    }
    if (!hasPending()) return;
    event.preventDefault();
    await drainThenClose();
  });
}
