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

import { PreviewPurpose } from '../core/preview-tier-budget.js';
import { invoke } from '../core/tauri.js';
import { normalizePathKey } from './path.js';

const OBJECT_URL_LIMIT = 1024;
const LOAD_CONCURRENCY_LIMIT = Math.max(
  2,
  Math.min(8, globalThis.navigator?.hardwareConcurrency || 4),
);
const PRIORITY = Object.freeze({ interactive: 0, visible: 1, background: 2 });
const objectUrls = new Map();
const pendingUrls = new Map();
const loadQueue = [];
let activeLoads = 0;
let loadSequence = 0;

export { PreviewPurpose };

function cachedObjectUrl(key) {
  const url = objectUrls.get(key);
  if (!url) return null;
  objectUrls.delete(key);
  objectUrls.set(key, url);
  return url;
}

function storeObjectUrl(key, bytes, mimeType) {
  const previous = objectUrls.get(key);
  if (previous) URL.revokeObjectURL(previous);
  const url = URL.createObjectURL(
    new Blob([new Uint8Array(bytes)], { type: mimeType || 'image/jpeg' }),
  );
  objectUrls.delete(key);
  objectUrls.set(key, url);
  while (objectUrls.size > OBJECT_URL_LIMIT) {
    const [oldestKey, oldestUrl] = objectUrls.entries().next().value;
    objectUrls.delete(oldestKey);
    URL.revokeObjectURL(oldestUrl);
  }
  return url;
}

function photoKey(path, purpose) {
  return `photo:${purpose}:${normalizePathKey(path)}`;
}

function storedKey(key) {
  return `stored:${key}`;
}

function priorityRank(priority) {
  return PRIORITY[priority] ?? PRIORITY.background;
}

function pumpLoadQueue() {
  while (activeLoads < LOAD_CONCURRENCY_LIMIT && loadQueue.length) {
    loadQueue.sort((left, right) => left.priority - right.priority || left.sequence - right.sequence);
    const job = loadQueue.shift();
    if (![...job.demand].some((isCurrent) => isCurrent())) {
      pendingUrls.delete(job.cacheKey);
      job.resolve(null);
      continue;
    }
    job.started = true;
    activeLoads += 1;
    Promise.resolve()
      .then(job.run)
      .then(job.resolve, job.reject)
      .finally(() => {
        activeLoads -= 1;
        pendingUrls.delete(job.cacheKey);
        pumpLoadQueue();
      });
  }
}

function scheduleStoredPreview(cacheKey, command, args, mimeType, priority, isCurrent) {
  const existing = pendingUrls.get(cacheKey);
  if (existing) {
    existing.job.demand.add(isCurrent);
    if (!existing.job.started) {
      existing.job.priority = Math.min(existing.job.priority, priorityRank(priority));
    }
    return existing.promise;
  }

  let resolve;
  let reject;
  const promise = new Promise((onResolve, onReject) => {
    resolve = onResolve;
    reject = onReject;
  });
  const job = {
    cacheKey,
    priority: priorityRank(priority),
    sequence: loadSequence,
    started: false,
    demand: new Set([isCurrent]),
    resolve,
    reject,
    run: () => [...job.demand].some((current) => current())
      ? invoke(command, args).then((bytes) =>
          // An array of numbers or raw bytes; neither with nothing in it is a picture.
          (bytes?.byteLength ?? bytes?.length) ? storeObjectUrl(cacheKey, bytes, mimeType) : null)
      : null,
  };
  loadSequence += 1;
  pendingUrls.set(cacheKey, { promise, job });
  loadQueue.push(job);
  pumpLoadQueue();
  return promise;
}

export async function loadPhotoPreviews(photos, purpose, includeBytes = false) {
  const paths = [...new Set((photos || []).filter(Boolean))];
  if (!paths.length) return [];

  const resolved = new Map();
  const missing = [];
  for (const path of paths) {
    const url = includeBytes ? null : cachedObjectUrl(photoKey(path, purpose));
    if (url) {
      resolved.set(path, { path, url, bytes: null, mimeType: null, error: null });
    } else {
      missing.push(path);
    }
  }

  if (missing.length) {
    const rows = await invoke('load_photo_previews', { photos: missing, purpose });
    for (const row of rows || []) {
      const url = row?.bytes?.length
        ? storeObjectUrl(photoKey(row.path, purpose), row.bytes, row.mimeType)
        : null;
      resolved.set(row.path, { ...row, url });
    }
  }

  return paths.map((path) => resolved.get(path) || {
    path,
    url: null,
    bytes: null,
    mimeType: null,
    error: 'Preview unavailable',
  });
}

// Forget the stored previews whose key starts with `prefix` once their files
// are gone: the next load asks the backend again.
export function forgetStoredPreviews(prefix) {
  const head = storedKey(prefix);
  for (const [key, url] of objectUrls) {
    if (!key.startsWith(head)) continue;
    objectUrls.delete(key);
    URL.revokeObjectURL(url);
  }
}

export function getStoredPreviewUrl(key) {
  return cachedObjectUrl(storedKey(key));
}

export async function loadStoredPreview(
  key,
  command,
  args,
  mimeType = 'image/webp',
  priority = 'background',
  isCurrent = () => true,
) {
  const cacheKey = storedKey(key);
  const cached = cachedObjectUrl(cacheKey);
  if (cached) return cached;
  return scheduleStoredPreview(cacheKey, command, args, mimeType, priority, isCurrent);
}

/// Refetch a stored preview whose file changed on disk (an edited photo's
/// developed rendition). Only an entry already shown is refetched; the swap
/// revokes the old URL. Resolves to the new URL, or null when nothing was shown.
export function reloadStoredPreview(key, command, args, mimeType = 'image/webp') {
  const cacheKey = storedKey(key);
  if (!objectUrls.has(cacheKey)) return Promise.resolve(null);
  return invoke(command, args).then((bytes) =>
    (bytes?.byteLength ?? bytes?.length) ? storeObjectUrl(cacheKey, bytes, mimeType) : null);
}
