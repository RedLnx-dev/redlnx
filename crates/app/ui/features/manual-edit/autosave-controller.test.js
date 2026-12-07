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

import { describe, expect, test } from 'bun:test';
import { createDevelopAutosaveController } from './autosave-controller.js';
import { persistMasterDevelop } from './master-persistence.js';

function harness(options = {}) {
  let session = {
    photoPath: 'photo.raf',
    adjustments: { exposure: 0 },
    activeVariantId: null,
  };
  let sidecar = null;
  let saves = 0;
  let nextTimer = 0;
  const timers = new Map();
  const controller = createDevelopAutosaveController({
    getSnapshot: () => session,
    persist: async (snapshot) => {
      saves += 1;
      sidecar = structuredClone(snapshot.adjustments);
      return { stillCurrent: snapshot.adjustments === session.adjustments };
    },
    setTimer: (callback) => {
      const id = ++nextTimer;
      timers.set(id, callback);
      return id;
    },
    clearTimer: (id) => timers.delete(id),
    ...options,
  });
  return {
    controller,
    edit(adjustments) {
      session = { ...session, adjustments };
      controller.noteEdit();
    },
    rereadSidecar: () => structuredClone(sidecar),
    runTimers() {
      const callbacks = [...timers.values()];
      timers.clear();
      callbacks.forEach((callback) => callback());
    },
    saves: () => saves,
    session: () => session,
  };
}

describe('develop autosave', () => {
  test('a settled edit flushes through the shared persistence boundary', async () => {
    const h = harness();
    h.edit({ exposure: 1.25 });

    await h.controller.flush();

    expect(h.saves()).toBe(1);
    expect(h.rereadSidecar()).toEqual(h.session().adjustments);
  });

  test('never flushes while a pointer gesture is active', async () => {
    const h = harness();
    h.controller.beginGesture(7);
    h.edit({ exposure: 0.75 });
    h.runTimers();
    await Promise.resolve();
    expect(h.saves()).toBe(0);

    h.controller.endGesture(7);
    h.runTimers();
    await Promise.resolve();
    await Promise.resolve();
    expect(h.saves()).toBe(1);
  });

  test('settle keeps the latest edit in the XMP save', async () => {
    let session = {
      photoPath: 'photo.raf',
      adjustments: { exposure: 0 },
      activeVariantId: null,
    };
    let sidecar = null;
    const commands = {
      saveXmpSidecar: async (adjustments) => {
        sidecar = structuredClone(adjustments);
        return 'photo.xmp';
      },
    };
    const controller = createDevelopAutosaveController({
      getSnapshot: () => session,
      persist: async (snapshot) => {
        await persistMasterDevelop(snapshot.adjustments, commands);
        return { stillCurrent: snapshot.adjustments === session.adjustments };
      },
    });

    session = { ...session, adjustments: { exposure: 0.5 } };
    controller.noteEdit();
    await controller.flush();
    session = { ...session, adjustments: { exposure: 1.25 } };
    controller.noteEdit();
    await controller.flush();

    expect(sidecar).toEqual({ exposure: 1.25 });
  });

  test('a gesture that never ends stops blocking the flush once it goes stale', async () => {
    let clock = 10_000;
    const h = harness({ now: () => clock, gestureStaleMs: 8000 });
    h.controller.beginGesture(3);
    h.edit({ exposure: 0.4 });

    await h.controller.flush();
    expect(h.saves()).toBe(0);

    clock += 8001;
    await h.controller.flush();

    expect(h.saves()).toBe(1);
    expect(h.rereadSidecar()).toEqual(h.session().adjustments);
  });

  test('a pointer that never got its up event is released with the gestures', async () => {
    const h = harness();
    h.controller.beginGesture(11);
    h.edit({ exposure: -0.2 });

    await h.controller.flush();
    expect(h.saves()).toBe(0);

    h.controller.releaseGestures();
    await h.controller.flush();

    expect(h.saves()).toBe(1);
    expect(h.controller.hasPending()).toBe(false);
  });

  test('a flush issued while a save is in flight waits for that save', async () => {
    let session = { photoPath: 'photo.raf', adjustments: { exposure: 1 }, activeVariantId: null };
    let releaseSave;
    let saveFinished = false;
    let saves = 0;
    const controller = createDevelopAutosaveController({
      getSnapshot: () => session,
      persist: async (snapshot) => {
        saves += 1;
        await new Promise((resolve) => { releaseSave = resolve; });
        saveFinished = true;
        return { stillCurrent: snapshot.adjustments === session.adjustments };
      },
    });

    controller.noteEdit();
    const autosaving = controller.flush();
    await Promise.resolve();

    let sawSaveFinished = null;
    const navigating = controller.flush().then(() => {
      sawSaveFinished = saveFinished;
    });
    await Promise.resolve();
    await Promise.resolve();

    releaseSave();
    await Promise.all([autosaving, navigating]);

    expect(saves).toBe(1);
    expect(sawSaveFinished).toBe(true);
    expect(controller.hasPending()).toBe(false);
  });

  test('a newer edit arriving during a save is flushed before drain completes', async () => {
    let session = { photoPath: 'photo.raf', adjustments: { exposure: 1 }, activeVariantId: null };
    let releaseFirst;
    let saves = 0;
    let sidecar = null;
    const controller = createDevelopAutosaveController({
      getSnapshot: () => session,
      persist: async (snapshot) => {
        saves += 1;
        if (saves === 1) await new Promise((resolve) => { releaseFirst = resolve; });
        sidecar = structuredClone(snapshot.adjustments);
        return { stillCurrent: snapshot.adjustments === session.adjustments };
      },
    });

    controller.noteEdit();
    const flushing = controller.flush();
    await Promise.resolve();
    session = { ...session, adjustments: { exposure: 2 } };
    controller.noteEdit();
    releaseFirst();
    await flushing;

    expect(saves).toBe(2);
    expect(sidecar).toEqual(session.adjustments);
  });
});
