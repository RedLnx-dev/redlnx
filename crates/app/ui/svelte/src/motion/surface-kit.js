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

// What the Mood panel's GPU surfaces share: the renderer's life, the theme's colours, the motion
// switches, a redraw loop capped at maxFps, and decoding the photo they draw.

/// Keeps a renderer for `canvas` across lost and restored contexts and reports the canvas's
/// CSS size. `create(canvas)` makes the renderer (null without WebGL2); `changed(renderer)` runs
/// when one appears or goes (null); `resized(width, height)` on every size change. Returns the
/// cleanup, which disposes the renderer.
export function mountSurface(canvas, create, { changed, resized }) {
  let renderer = create(canvas);
  changed(renderer);
  const lost = (event) => {
    event.preventDefault();
    renderer = null;
    changed(null);
  };
  const restored = () => {
    renderer = create(canvas);
    changed(renderer);
  };
  canvas.addEventListener('webglcontextlost', lost);
  canvas.addEventListener('webglcontextrestored', restored);
  const resize = new ResizeObserver(([entry]) => resized(entry.contentRect.width, entry.contentRect.height));
  resize.observe(canvas);
  return () => {
    resize.disconnect();
    canvas.removeEventListener('webglcontextlost', lost);
    canvas.removeEventListener('webglcontextrestored', restored);
    renderer?.dispose();
    renderer = null;
  };
}

/// Decodes a URL (blob: from the viewer or the filmstrip), Blob, image, canvas or ImageBitmap
/// off the main thread into an ImageBitmap whose long side is at most maxPx.
export async function decodeImage(source, maxPx) {
  let decoded = source;
  if (typeof source === 'string') {
    // Read through an image, not fetch: the built app's CSP allows blob: in img-src, not in
    // connect-src, and a dev run does not enforce it.
    decoded = new Image();
    decoded.src = source;
    await decoded.decode();
  }
  const full = await createImageBitmap(decoded);
  const scale = maxPx / Math.max(full.width, full.height);
  if (scale >= 1) return full;
  const small = await createImageBitmap(full, { resizeWidth: Math.round(full.width * scale), resizeHeight: Math.round(full.height * scale), resizeQuality: 'high' });
  full.close();
  return small;
}

const THEME_ATTRIBUTES = ['data-theme', 'data-scheme', 'data-a11y-contrast', 'data-a11y-colorblind'];

/// Steps every surface shares, in value units: an arrow key or a wheel notch moves STEP, with
/// Shift (precision, on every surface) FINE_STEP; Page keys move PAGE_STEP. A pointer drag
/// moves FINE_SCALE as far with Shift.
export const STEP = 5;
export const FINE_STEP = 1;
export const PAGE_STEP = 20;
export const FINE_SCALE = 0.3;
export const arrowStep = (event) => (event.shiftKey ? FINE_STEP : STEP);

/// Wheel notches turned up (positive) or down, fractional on a touchpad: about 100 px of
/// scroll per notch, lines and pages scaled to pixels. With Shift some browsers report the
/// wheel on deltaX.
export function wheelNotches(event) {
  const px = event.deltaMode === 1 ? 33 : event.deltaMode === 2 ? 400 : 1;
  return (-(event.deltaY || event.deltaX) * px) / 100;
}

/// The surface's colours from the theme tokens as seen from `element`, as 0..1 floats: --bg-input
/// as `base` and --text as `ink`, the same two sorted by lightness as `dark` and `light` (a dark
/// surface stays dark in a light scheme too), and --primary as `accent` in #rrggbb for u_color.
/// Resolved through a 2D canvas, which accepts any CSS colour the tokens use (hex, color-mix).
export function themePalette(element) {
  const style = getComputedStyle(element);
  const context = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  const rgb = (token, fallback) => {
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = fallback;
    context.fillStyle = style.getPropertyValue(token).trim() || fallback;
    context.fillRect(0, 0, 1, 1);
    return [...context.getImageData(0, 0, 1, 1).data.slice(0, 3)];
  };
  const lightness = ([r, g, b]) => 0.2126 * r + 0.7152 * g + 0.0722 * b;
  const background = rgb('--bg-input', '#08080a');
  const text = rgb('--text', '#d1d1d6');
  const [dark, light] = lightness(background) <= lightness(text) ? [background, text] : [text, background];
  const hex = rgb('--primary', '#e63946').map((c) => c.toString(16).padStart(2, '0')).join('');
  const unit = (rgb8) => rgb8.map((c) => c / 255);
  return { base: unit(background), ink: unit(text), dark: unit(dark), light: unit(light), accent: `#${hex}` };
}

/// Calls `changed` when the theme attributes change. Returns the disconnect.
export function observeTheme(changed) {
  const observer = new MutationObserver(changed);
  observer.observe(document.documentElement, { attributes: true, attributeFilter: THEME_ATTRIBUTES });
  return () => observer.disconnect();
}

/// Calls `changed(allowed)` now and whenever the OS setting or RedLnx's own motion switch
/// (html[data-motion="off"]) changes. Returns the unsubscribe.
export function observeMotion(changed) {
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const sync = () => changed(!reduced.matches && document.documentElement.dataset.motion !== 'off');
  sync();
  reduced.addEventListener('change', sync);
  window.addEventListener('redlnx:motion-changed', sync);
  return () => {
    reduced.removeEventListener('change', sync);
    window.removeEventListener('redlnx:motion-changed', sync);
  };
}

/// A requestAnimationFrame loop that calls `step(ms)` at most maxFps times a second, with the
/// real time since the last step (clamped to 100 ms, so a stalled tab does not jump). `step`
/// returns false to stop the loop.
export function frameLoop(maxFps, step) {
  let frame = null;
  let last = 0;
  let due = 0;
  function tick(now) {
    frame = requestAnimationFrame(tick);
    // Display frames between two due steps are skipped; 1 ms of slack for early timestamps.
    if (now < due - 1) return;
    const interval = 1000 / maxFps();
    due = now - due > interval ? now + interval : due + interval;
    const ms = Math.min(now - last, 100);
    last = now;
    if (step(ms) === false) stop();
  }
  function start() {
    if (frame) return;
    last = performance.now();
    due = last;
    frame = requestAnimationFrame(tick);
  }
  function stop() {
    if (frame) cancelAnimationFrame(frame);
    frame = null;
  }
  return { start, stop, running: () => Boolean(frame) };
}
