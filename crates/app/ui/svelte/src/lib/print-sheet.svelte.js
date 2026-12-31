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

// Entry bridge for the Print Workspace: routes every app entry point (context
// menu, library dock, filmstrip, export page, Ctrl/Cmd+P) to the desk store,
// and wraps print backend IPC commands.

import { invoke } from '../../core/tauri.js';
import { flushDevelopAutosave } from '../../features/manual-edit/autosave.js';
import { resolveAssetIdByPath } from './asset-by-path.js';
import { desk, openPrint } from './print/desk.svelte.js';
import { startPhotos } from './print/photos.svelte.js';
import { softProof } from './soft-proof.svelte.js';

export { flushDevelopAutosave };
export { desk, openPrint };

// A photo known by path alone (hidden by the filmstrip's filter, exported from
// files) would show the camera's picture: its develop is stored by asset id.
const withAssetId = async (asset) =>
  asset.asset_id ? asset : { ...asset, asset_id: await resolveAssetIdByPath(asset.path) };

/// Opens the Print Workspace on `assets`, with optional `view` callback returning
/// all photos in the active library/develop view.
export async function openPrintSheet(assets, view = null) {
  startPhotos(flushDevelopAutosave());
  openPrint(await Promise.all(assets.map(withAssetId)), view);
}

// Saved layouts & jobs (format-versioned JSON in app data).
export const listPrintLayouts = () => invoke('print_layouts_list');
export const savePrintLayout = (layout) => invoke('print_layout_save', { layout });
export const renamePrintLayout = (id, name) => invoke('print_layout_rename', { id, name });
export const deletePrintLayout = (id) => invoke('print_layout_delete', { id });

export const listPrintJobs = () => invoke('print_jobs_list');
export const savePrintJob = (job) => invoke('print_job_save', { job });
export const renamePrintJob = (id, name) => invoke('print_job_rename', { id, name });
export const deletePrintJob = (id) => invoke('print_job_delete', { id });

// Native OS print window and PDF viewer fallback.
export const openNativePrintDialog = () => invoke('print_open_native_dialog');
export const openPrintedSheet = () => invoke('open_print_sheet');

// Cached watermark-library image assets for identity plates (URL + natural aspect).
const plateCache = new Map();

export async function loadPlateAsset(reference) {
  const key = String(reference || '').trim();
  if (!key) return null;
  if (plateCache.has(key)) return plateCache.get(key);
  const promise = (async () => {
    try {
      const raw = await invoke('print_watermark_asset_bytes', { reference: key });
      if (!raw) return null;
      const bytes = raw instanceof Uint8Array ? raw : new Uint8Array(raw);
      if (!bytes.byteLength) return null;
      const blob = new Blob([bytes]);
      const url = URL.createObjectURL(blob);
      const dims = await new Promise((resolve) => {
        const img = new Image();
        img.onload = () => resolve({ width: img.naturalWidth || 1, height: img.naturalHeight || 1 });
        img.onerror = () => resolve({ width: 1, height: 1 });
        img.src = url;
      });
      return { url, width: dims.width, height: dims.height };
    } catch (_) {
      plateCache.delete(key);
      return null;
    }
  })();
  plateCache.set(key, promise);
  return promise;
}

// Soft-proof 17x17x17 LUT cache for live print workspace preview.
const proofLutCache = new Map();

/// What a sheet's proof depends on, the imported profiles as they stand included.
export const printProofKey = ({ profile, intent, blackPoint, paperWhite }) =>
  [profile, intent, blackPoint ? 1 : 0, paperWhite ? 1 : 0, softProof.imports].join('|');

/// Rejects a profile no sheet can be written in; empty for one that does not say
/// how its colours then look, which prints and cannot be shown.
export async function loadPrintSoftProofLut({ profile, intent, blackPoint, paperWhite }) {
  const key = printProofKey({ profile, intent, blackPoint, paperWhite });
  if (proofLutCache.has(key)) return proofLutCache.get(key);
  const bytes = new Uint8Array(await invoke('print_soft_proof_lut', { profile, intent, blackPoint, paperWhite }));
  proofLutCache.set(key, bytes);
  return bytes;
}

/// Apply a 17x17x17 RGB8 soft-proof LUT to an image URL on a small offscreen
/// canvas for live print-sheet proofing, `maxDim` px on its long side at most,
/// returning a cached data URL.
const proofedImageCache = new Map();

export async function proofImageUrl(srcUrl, lut, cacheKey, maxDim) {
  if (!srcUrl || !lut) return srcUrl;
  const key = `${cacheKey}|${maxDim}|${srcUrl}`;
  if (proofedImageCache.has(key)) return proofedImageCache.get(key);
  const img = await new Promise((resolve) => {
    const el = new Image();
    el.crossOrigin = 'anonymous';
    el.onload = () => resolve(el);
    el.onerror = () => resolve(null);
    el.src = srcUrl;
  });
  if (!img || !img.naturalWidth || !img.naturalHeight) return srcUrl;
  const scale = Math.min(1, maxDim / Math.max(img.naturalWidth, img.naturalHeight));
  const w = Math.max(1, Math.round(img.naturalWidth * scale));
  const h = Math.max(1, Math.round(img.naturalHeight * scale));
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d');
  ctx.drawImage(img, 0, 0, w, h);
  const frame = ctx.getImageData(0, 0, w, h);
  const data = frame.data;
  const N = 17;
  const step = (N - 1) / 255;
  for (let i = 0; i < data.length; i += 4) {
    const rf = data[i] * step;
    const gf = data[i + 1] * step;
    const bf = data[i + 2] * step;
    const r0 = Math.min(N - 2, rf | 0);
    const g0 = Math.min(N - 2, gf | 0);
    const b0 = Math.min(N - 2, bf | 0);
    const fr = rf - r0;
    const fg = gf - g0;
    const fb = bf - b0;
    const at = (r, g, b, c) => lut[((b * N + g) * N + r) * 3 + c];
    for (let c = 0; c < 3; c += 1) {
      const c00 = at(r0, g0, b0, c) * (1 - fr) + at(r0 + 1, g0, b0, c) * fr;
      const c10 = at(r0, g0 + 1, b0, c) * (1 - fr) + at(r0 + 1, g0 + 1, b0, c) * fr;
      const c01 = at(r0, g0, b0 + 1, c) * (1 - fr) + at(r0 + 1, g0, b0 + 1, c) * fr;
      const c11 = at(r0, g0 + 1, b0 + 1, c) * (1 - fr) + at(r0 + 1, g0 + 1, b0 + 1, c) * fr;
      const c0 = c00 * (1 - fg) + c10 * fg;
      const c1 = c01 * (1 - fg) + c11 * fg;
      data[i + c] = Math.round(c0 * (1 - fb) + c1 * fb);
    }
  }
  ctx.putImageData(frame, 0, 0);
  const url = canvas.toDataURL('image/jpeg', 0.9);
  if (proofedImageCache.size > 120) proofedImageCache.clear();
  proofedImageCache.set(key, url);
  return url;
}
