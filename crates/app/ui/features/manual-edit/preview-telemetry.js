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

let openId = 0;
let openToken = '';
let openOrigin = 0;
let framesLogged = 0;
let cameraPaintLogged = false;
let redlnxPaintLogged = false;

function profiling() {
  if (globalThis.window?.__REDLNX_PREVIEW_PROFILE) return true;
  try {
    return globalThis.localStorage?.getItem('redlnx.previewProfile') === '1';
  } catch (_) {
    return false;
  }
}

function now() {
  return globalThis.performance?.now?.() ?? 0;
}

function line(message) {
  console.log(`[preview] ${message}`);
}

export function photoToken(path) {
  let hash = 0x811c9dc5;
  const text = String(path ?? '');
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, '0');
}

export function beginOpen(path) {
  openId += 1;
  openToken = photoToken(path);
  openOrigin = now();
  framesLogged = 0;
  cameraPaintLogged = false;
  redlnxPaintLogged = false;
  line(`open req=${openId} photo=${openToken}`);
  return openId;
}

export function channelSubscribed(subscription) {
  line(`channel subscribed sub=${subscription}`);
}

export function cameraPreviewResolved({ available, byteLength, requestMs, urlMs, queue }) {
  line(
    `camera req=${openId} photo=${openToken} ${available ? 'available' : 'unavailable'}` +
      ` bytes=${byteLength} fetch=${requestMs.toFixed(1)}ms url=${urlMs.toFixed(1)}ms` +
      ` started=${queue?.started ?? 0} superseded=${queue?.superseded ?? 0}` +
      ` completed=${queue?.completed ?? 0}`
  );
}

export function cameraPainted() {
  if (cameraPaintLogged) return;
  cameraPaintLogged = true;
  line(`camera-paint req=${openId} photo=${openToken} +${(now() - openOrigin).toFixed(1)}ms`);
}

export function shouldLogFrame() {
  return profiling() || framesLogged === 0;
}

export function frameSample({
  photoId,
  generation,
  fullRes,
  byteLength,
  parseMs,
  urlMs,
  decodeMs,
  painted,
}) {
  framesLogged += 1;
  line(
    `frame req=${openId} photo=${photoToken(photoId)} gen=${generation}` +
      `${fullRes ? ' full' : ''} bytes=${byteLength} parse=${parseMs.toFixed(2)}ms` +
      ` url=${urlMs.toFixed(2)}ms decode=${decodeMs.toFixed(1)}ms paint=${painted}`
  );
}

export function redlnxPainted() {
  if (redlnxPaintLogged) return;
  redlnxPaintLogged = true;
  line(`redlnx-paint req=${openId} photo=${openToken} +${(now() - openOrigin).toFixed(1)}ms`);
}

export function presentProxy(generation) {
  const raf = globalThis.requestAnimationFrame;
  if (typeof raf !== 'function') return;
  const startedAt = now();
  raf(() => raf(() => line(`present-proxy gen=${generation} ${(now() - startedAt).toFixed(1)}ms`)));
}
