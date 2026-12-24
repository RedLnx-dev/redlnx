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

import { motionMs, motionToken } from '../../shared/motion-preference.js';
import { releaseObjectUrl, retainObjectUrl } from './preview-object-urls.js';

// A fade, not movement: the reduced motion setting keeps it.
function fadeTiming() {
  return { duration: motionMs('--dur-fast'), easing: motionToken('--ease-out') };
}

function decoded(el) {
  if (typeof el.decode !== 'function') return Promise.resolve();
  return el.decode().catch(() => {});
}

export function createCrossfade({ imageEl, ghostEl } = {}) {
  // WebKit on macOS decodes large images asynchronously and paints the element
  // empty until it finishes: each new frame flashed blank.
  for (const el of [imageEl, ghostEl]) if (el) el.decoding = 'sync';
  let paintedTier = null;
  let paintedUrl = null;
  let ghostUrl = null;
  let fade = null;
  let seq = 0;

  function clearGhost() {
    if (fade) {
      fade.cancel();
      fade = null;
    }
    const previous = ghostUrl;
    ghostUrl = null;
    releaseObjectUrl(previous);
    if (!ghostEl) return;
    ghostEl.classList.add('hidden');
    ghostEl.removeAttribute('src');
    for (const property of ['inset', 'width', 'height']) ghostEl.style[property] = '';
  }

  // The ghost is out of the flow: percentage sizes resolve against the pane with
  // its padding, the image against the pane without it. Both offsets start from
  // the pane, and leave out the zoom transform the ghost copies on its own.
  function alignGhost() {
    const { offsetLeft, offsetTop, offsetWidth, offsetHeight } = imageEl;
    if (!(offsetWidth > 0 && offsetHeight > 0)) return;
    ghostEl.style.inset = `${offsetTop}px auto auto ${offsetLeft}px`;
    ghostEl.style.width = `${offsetWidth}px`;
    ghostEl.style.height = `${offsetHeight}px`;
  }

  function swap(url) {
    retainObjectUrl(url);
    const previous = paintedUrl;
    paintedUrl = url;
    imageEl.src = url;
    imageEl.style.opacity = '1';
    imageEl.classList.remove('hidden');
    releaseObjectUrl(previous);
  }

  async function swapDecoded(url, onDecoded) {
    swap(url);
    const startedAt = performance.now();
    await decoded(imageEl);
    onDecoded?.(performance.now() - startedAt);
  }

  async function paint(url, tier = null, onDecoded = null) {
    retainObjectUrl(url);
    try {
      await paintRetained(url, tier, onDecoded);
    } finally {
      releaseObjectUrl(url);
    }
  }

  async function paintRetained(url, tier, onDecoded) {
    const mine = ++seq;
    const crossfades =
      !!ghostEl &&
      !imageEl.closest?.('.is-cropping') &&
      tier !== null &&
      paintedTier !== null &&
      tier !== paintedTier &&
      !!imageEl.src &&
      !imageEl.classList.contains('hidden');
    const outgoing = crossfades ? paintedUrl ?? imageEl.src : null;
    retainObjectUrl(outgoing);
    clearGhost();
    if (tier !== null) paintedTier = tier;
    if (!outgoing) {
      await swapDecoded(url, onDecoded);
      return;
    }
    ghostUrl = outgoing;
    ghostEl.src = outgoing;
    alignGhost();
    ghostEl.style.transform = imageEl.style.transform;
    ghostEl.style.transformOrigin = imageEl.style.transformOrigin;
    ghostEl.style.opacity = '1';
    ghostEl.classList.remove('hidden');
    await decoded(ghostEl);
    if (mine !== seq) return;
    await swapDecoded(url, onDecoded);
    if (mine !== seq) return;
    fade = ghostEl.animate([{ opacity: 1 }, { opacity: 0 }], fadeTiming());
    try {
      await fade.finished;
    } catch (_) {
      return;
    }
    if (mine !== seq) return;
    clearGhost();
  }

  function reset() {
    seq += 1;
    paintedTier = null;
    clearGhost();
  }

  async function revealNative() {
    const mine = ++seq;
    clearGhost();
    imageEl.classList.remove('hidden');
    if (!imageEl.src || imageEl.closest?.('.is-cropping') || typeof imageEl.animate !== 'function') {
      imageEl.style.opacity = '0';
      return;
    }
    fade = imageEl.animate([{ opacity: 1 }, { opacity: 0 }], fadeTiming());
    try {
      await fade.finished;
    } catch (_) {
      return;
    }
    if (mine === seq) imageEl.style.opacity = '0';
  }

  function restoreDom() {
    seq += 1;
    clearGhost();
    imageEl.style.opacity = '1';
  }

  function clear() {
    reset();
    const previous = paintedUrl;
    paintedUrl = null;
    releaseObjectUrl(previous);
    imageEl.classList.add('hidden');
    imageEl.removeAttribute('src');
  }

  return { clear, paint, reset, restoreDom, revealNative };
}
