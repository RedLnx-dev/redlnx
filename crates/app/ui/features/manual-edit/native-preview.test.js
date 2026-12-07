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

import { beforeEach, expect, test } from 'bun:test';
import { releaseHeldNativeViewport, tauriDouble } from './tauri-double.js';
import { nativePaneRect, setNativeGeometryPreview, setupNativePreview } from './native-preview.js';
import { adoptPhoto, reset, setAdjustmentField, setShowBaseline } from './state.js';
import { publishPreviewZoom } from './preview-zoom-state.js';

function classList(...initial) {
  const values = new Set(initial);
  return {
    add: (...names) => names.forEach((name) => values.add(name)),
    contains: (name) => values.has(name),
    remove: (...names) => names.forEach((name) => values.delete(name)),
  };
}

let raf = null;
let mutation = null;
let section = null;

async function flush(times = 4) {
  for (let i = 0; i < times; i += 1) await Promise.resolve();
}

beforeEach(() => {
  reset();
  tauriDouble.invokeArgs.length = 0;
  tauriDouble.holdNativeViewport = false;
  tauriDouble.heldNativeViewportCalls.length = 0;
  publishPreviewZoom({ zoom: 1, panX: 0, panY: 0 });
  window.devicePixelRatio = 1.25;
  window.innerWidth = 1000;
  window.innerHeight = 700;
  window.requestAnimationFrame = (callback) => {
    raf = callback;
    return 1;
  };
  window.cancelAnimationFrame = () => {
    raf = null;
  };
  globalThis.ResizeObserver = class {
    observe() {}
    disconnect() {}
  };
  globalThis.MutationObserver = class {
    constructor(callback) {
      mutation = callback;
    }
    observe() {}
    disconnect() {}
  };
  globalThis.getComputedStyle = () => ({
    getPropertyValue: () => '#28282a',
  });
  section = { classList: classList('active') };
});

test('publishes one physical viewport per frame and closes it on page change', async () => {
  const area = {
    classList: classList('manual-edit-preview-area'),
    dataset: { viewerBackground: 'charcoal' },
    getBoundingClientRect: () => ({ x: 10, y: 20, width: 400, height: 200 }),
    closest: () => section,
  };
  const pane = {
    getBoundingClientRect: () => ({ x: 30, y: 40, width: 360, height: 160 }),
  };
  const image = { parentElement: pane };
  let opaqueCalls = 0;
  const eligibility = [];
  const teardown = setupNativePreview({
    areaEl: area,
    imageEl: image,
    onIneligible: () => {
      opaqueCalls += 1;
    },
    onEligibilityChange: (eligible) => eligibility.push(eligible),
  });
  adoptPhoto({ photo_path: 'photo.raw', width: 6000, height: 4000, adjustments: {} });
  setShowBaseline(true);
  setShowBaseline(false);
  expect(tauriDouble.invokeArgs).toHaveLength(0);
  raf();
  await Promise.resolve();
  const first = tauriDouble.invokeArgs.at(-1);
  expect(first.command).toBe('set_native_preview_viewport');
  expect(first.args.viewport).toMatchObject({
    active: true,
    cssX: 30,
    cssY: 40,
    cssWidth: 360,
    cssHeight: 160,
    viewerRect: { x: 10, y: 20, width: 400, height: 200 },
    frameWidth: 6000,
    frameHeight: 4000,
    dpr: 1.25,
    surfaceWidth: 1250,
    surfaceHeight: 875,
    previewRotationDegrees: 0,
    previewCrop: null,
    previewGeometryActive: false,
    mode: 'ordinary',
    viewerBackdrop: { key: 'charcoal', rgba: [40, 40, 42, 255] },
  });
  // The before/after view stays on the native route.
  expect(eligibility).toEqual([true]);
  area.classList.add('native-preview-scopes-open');
  mutation();
  raf();
  await Promise.resolve();
  expect(tauriDouble.invokeArgs.at(-1).args.viewport.mode).toBe('ordinary');
  expect(eligibility).toEqual([true]);
  expect(opaqueCalls).toBe(0);
  section.classList.remove('active');
  mutation();
  expect(opaqueCalls).toBe(1);
  expect(eligibility).toEqual([true, false]);
  raf();
  await flush();
  expect(tauriDouble.invokeArgs.at(-1).args.viewport.active).toBe(false);
  teardown();
  expect(eligibility).toEqual([true, false]);
});

test('crop padding gives native pixels and overlay fractions the same image box', () => {
  const pane = { getBoundingClientRect: () => ({ x: 100, y: 50, width: 1000, height: 700 }) };
  for (const padding of [0, 12, 24]) {
    globalThis.getComputedStyle = () => ({
      getPropertyValue: (name) => name.startsWith('padding-') ? `${padding}px` : '0px',
    });
    const rect = nativePaneRect(pane);
    expect(rect).toEqual({ x: 100 + padding, y: 50 + padding, width: 1000 - 2 * padding, height: 700 - 2 * padding });
  }
});

test('streams live geometry through the resident viewport and can await the commit pose', async () => {
  const area = {
    classList: classList('manual-edit-preview-area'),
    dataset: { viewerBackground: 'charcoal' },
    getBoundingClientRect: () => ({ x: 0, y: 0, width: 600, height: 400 }),
    closest: () => section,
  };
  const image = { parentElement: area };
  const teardown = setupNativePreview({ areaEl: area, imageEl: image });
  raf();
  await flush();

  setNativeGeometryPreview({ rotationDegrees: 7.5, active: true });
  raf();
  await flush();
  expect(tauriDouble.invokeArgs.at(-1).args.viewport).toMatchObject({
    previewRotationDegrees: 7.5,
    previewCrop: null,
    previewGeometryActive: true,
  });

  await setNativeGeometryPreview({
    crop: { left: 0.1, top: 0.2, right: 0.9, bottom: 0.8 },
    active: false,
    immediate: true,
    wait: true,
  });
  expect(tauriDouble.invokeArgs.at(-1).args.viewport).toMatchObject({
    previewRotationDegrees: 7.5,
    previewCrop: { left: 0.1, top: 0.2, right: 0.9, bottom: 0.8 },
    previewGeometryActive: false,
  });
  teardown();
});

test('coalesces native zoom viewports while one invoke is in flight', async () => {
  const area = {
    classList: classList('manual-edit-preview-area'),
    dataset: { viewerBackground: 'charcoal' },
    getBoundingClientRect: () => ({ x: 0, y: 0, width: 600, height: 400 }),
    closest: () => section,
  };
  const image = { parentElement: area };
  tauriDouble.holdNativeViewport = true;
  const teardown = setupNativePreview({ areaEl: area, imageEl: image });

  raf();
  expect(tauriDouble.heldNativeViewportCalls).toHaveLength(1);

  publishPreviewZoom({ zoom: 2, panX: 10, panY: 20 });
  raf();
  publishPreviewZoom({ zoom: 4, panX: 30, panY: 40 });
  raf();
  expect(tauriDouble.heldNativeViewportCalls).toHaveLength(1);

  releaseHeldNativeViewport();
  await flush();
  expect(tauriDouble.heldNativeViewportCalls).toHaveLength(1);
  expect(tauriDouble.heldNativeViewportCalls[0].viewport).toMatchObject({
    zoom: 4,
    panX: 30,
    panY: 40,
  });

  tauriDouble.holdNativeViewport = false;
  releaseHeldNativeViewport();
  teardown();
});

// The viewport is geometry: a colour edit changes nothing it reads, so it must
// not pay a DOM measure plus an IPC. Mode changes still must.
test('a colour edit does not measure or publish the viewport', async () => {
  const area = {
    classList: classList('manual-edit-preview-area'),
    dataset: { viewerBackground: 'charcoal' },
    getBoundingClientRect: () => ({ x: 0, y: 0, width: 600, height: 400 }),
    closest: () => section,
  };
  const image = { parentElement: area };
  const teardown = setupNativePreview({ areaEl: area, imageEl: image });
  adoptPhoto({ photo_path: 'photo.raw', width: 6000, height: 4000, adjustments: { exposure: 0 } });
  raf();
  await flush();
  const published = tauriDouble.invokeArgs.length;
  expect(published).toBeGreaterThan(0);

  raf = null;
  setAdjustmentField('exposure', 0.4);
  expect(raf).toBeNull();

  setShowBaseline(true);
  expect(raf).not.toBeNull();
  raf();
  await flush();
  expect(tauriDouble.invokeArgs.length).toBeGreaterThan(published);
  teardown();
});
