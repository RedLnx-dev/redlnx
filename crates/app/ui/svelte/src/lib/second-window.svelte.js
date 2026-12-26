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

// The main window's side of the second window: opens and closes it and, while
// its page watches, sends it the photo in focus, develop view state (before/after
// and live crop), theme/language attributes, and compressed-route frame notices
// over Tauri events (`emitTo`). Closed, only the open event is listened to.
import { dispatchForwardedShortcut } from '../../core/shortcuts.js';
import { tauriApi } from '../../core/tauri.js';
import { onFrame } from '../../features/manual-edit/renderSession.js';
import {
  invoke,
  isMissingAsset,
  libraryAssetDetails,
  listen,
  previewVariantId,
  showToast,
} from './library-bridge.js';
import { cropOnCanvas } from './crop-apply.js';
import { cropMode } from './crop-mode.svelte.js';
import { gradedAssets, onLibraryDataChanged } from './library/library-filter.svelte.js';
import { librarySelection, selectionAnchor } from './library/library-selection.svelte.js';
import { onPhotosMoved } from './moved-photos.js';
import { EDIT_SECTIONS, onSectionChanged } from './shell-bridge.js';
import { core, manualEdit } from './store-bridge.js';
import { traySelectionAssets } from './tray-selection.svelte.js';

const TO_SECOND = 'second-window://to-second';
const TO_MAIN = 'second-window://to-main';
const DEVELOP_SECTIONS = Object.values(EDIT_SECTIONS);
// What dresses <html>: the second page wears the same.
const LOOK = [
  'data-theme',
  'data-scheme',
  'data-a11y-contrast',
  'data-a11y-colorblind',
  'data-motion',
  'lang',
  'dir',
  'style',
];

// The keys the second window passes on when a grade would land on a photo it does
// not show.
const STEPPING_ACTIONS = new Set([
  'global.secondWindow',
  'cull.previous',
  'cull.next',
  'develop.previous',
  'develop.next',
]);

const FORWARDED_ACTIONS = new Set([
  ...STEPPING_ACTIONS,
  'cull.rating0',
  'cull.rating1',
  'cull.rating2',
  'cull.rating3',
  'cull.rating4',
  'cull.rating5',
  'cull.pick',
  'cull.reject',
  'cull.unflag',
  'cull.colorRed',
  'cull.colorYellow',
  'cull.colorGreen',
  'cull.colorBlue',
  'develop.rating0',
  'develop.rating1',
  'develop.rating2',
  'develop.rating3',
  'develop.rating4',
  'develop.rating5',
  'develop.pick',
  'develop.reject',
  'develop.unflag',
  'develop.colorRed',
  'develop.colorYellow',
  'develop.colorGreen',
  'develop.colorBlue',
]);

export const secondWindow = $state({ open: false });

let viewerPhoto = $state.raw(null);
let developPhoto = $state.raw(null);
let disconnect = null;
let toggling = false;

/// The photo the library viewer shows. Returns what takes it back.
export function showViewerPhoto(asset) {
  viewerPhoto = asset;
  return () => {
    if (viewerPhoto === asset) viewerPhoto = null;
  };
}

/// The photo open in the editor.
export function showDevelopPhoto(asset) {
  developPhoto = asset;
}

function sendToSecond(payload) {
  void tauriApi?.event?.emitTo?.('second', TO_SECOND, payload)?.catch(() => {});
}

function liveCropOf(editState) {
  if (!editState?.cropTool) return null;
  const crop = cropMode.rect ?? editState.adjustments?.transform?.crop;
  if (!crop) return null;
  const left = Number(crop.left ?? 0);
  const top = Number(crop.top ?? 0);
  const right = Number(crop.right ?? 1);
  const bottom = Number(crop.bottom ?? 1);
  if (!(left >= 0 && top >= 0 && right <= 1 && bottom <= 1 && left < right && top < bottom)) {
    return null;
  }
  if (!editState.cropWindow && left === 0 && top === 0 && right === 1 && bottom === 1) return null;
  return cropOnCanvas({ left, top, right, bottom }, editState.cropWindow);
}

function describe(asset, develop) {
  const rowKey = String(asset.variant_id || asset.asset_id || '');
  const graded = rowKey ? gradedAssets.byId[rowKey] : null;
  const source = graded ? { ...asset, ...graded } : asset;
  return {
    path: source.path,
    assetId: source.asset_id ? String(source.asset_id) : null,
    variantId: previewVariantId(source),
    rating: Number(source.rating) || 0,
    flag: source.pick ? 1 : source.reject ? -1 : 0,
    colorLabel: Number(source.color_label) || 0,
    developed: Boolean(source.developed),
    width: Number(source.width) || 0,
    height: Number(source.height) || 0,
    develop,
  };
}

function connect() {
  const root = document.documentElement;
  let section = $state(core.getState().currentSection);
  // The hellos of the page: 0 while it is hidden or not up yet. A reloaded page
  // says it again and gets everything again.
  let watching = $state(0);
  let photo = $state.raw(null);
  let editSnapshot = $state.raw(manualEdit.getState());
  let disposed = false;
  let unlistenMain = null;
  let developViewFrame = 0;

  const offSection = onSectionChanged((next) => { section = next; });
  const offEdit = manualEdit.subscribe((next) => { editSnapshot = next; });

  const offMoved = onPhotosMoved((pathNow) => {
    if (!photo?.path) return;
    const moved = pathNow(photo.path);
    if (!moved || moved === photo.path) return;
    const from = photo.path;
    photo = { ...photo, path: moved };
    if (watching) sendToSecond({ type: 'renamed', from, to: moved, assetId: photo.asset_id ? String(photo.asset_id) : null });
  });

  const offLibraryData = onLibraryDataChanged((event) => {
    if (event?.detail?.folders === false) return;
    if (watching) sendToSecond({ type: 'check-alive' });
    const current = photo;
    const assetId = current?.asset_id ? String(current.asset_id) : null;
    if (!assetId) return;
    void libraryAssetDetails(assetId).then(
      (details) => {
        if (disposed || details) return;
        if (photo && String(photo.asset_id) === assetId) {
          photo = null;
          if (watching) sendToSecond({ type: 'removed', assetId });
        }
      },
      (error) => {
        // Any other failure says nothing of the photo.
        if (disposed || !isMissingAsset(error)) return;
        if (photo && String(photo.asset_id) === assetId) {
          photo = null;
          if (watching) sendToSecond({ type: 'removed', assetId });
        }
      },
    );
  });

  // Whether a grade from the second window lands on what it shows, asked when the
  // key arrives: the focus here can have moved on since the window was told. A
  // locked window stands for its photo alone, not for the others marked with it.
  function gradesShown({ shown, locked }) {
    if (!shown || !photo) return false;
    const isShown = (asset) => {
      const { assetId, variantId, path } = describe(asset, false);
      return variantId === shown.variantId && (assetId ? assetId === shown.assetId : path === shown.path);
    };
    if (!isShown(photo)) return false;
    if (!locked) return true;
    const develop = DEVELOP_SECTIONS.includes(section);
    return (develop ? traySelectionAssets() : Object.values(librarySelection.assets)).every(isShown);
  }

  void listen?.(TO_MAIN, ({ payload }) => {
    if (disposed || !payload) return;
    if (payload.type === 'hello') watching += 1;
    else if (payload.type === 'away') watching = 0;
    else if (payload.type === 'key' && payload.event) {
      dispatchForwardedShortcut(payload.event, gradesShown(payload) ? FORWARDED_ACTIONS : STEPPING_ACTIONS);
    }
  })?.then((off) => {
    if (disposed) off?.();
    else {
      unlistenMain = off;
      sendToSecond({ type: 'ask' });
    }
  })?.catch(() => {});

  const stop = $effect.root(() => {
    // Outside the library and the editor the last photo stays.
    $effect(() => {
      void gradedAssets.revision;
      const develop = DEVELOP_SECTIONS.includes(section);
      const selected =
        librarySelection.assets[selectionAnchor.key] ??
        Object.values(librarySelection.assets)[0] ??
        null;
      const focused = develop
        ? developPhoto
        : section === 'catalog'
          ? (viewerPhoto ?? selected)
          : null;
      if (focused) photo = focused;
      if (watching) {
        sendToSecond({ type: 'photo', photo: photo ? describe(photo, develop) : null });
      }
    });

    // Live before/after and crop tool framing for the active develop photo.
    let lastBeforeRef = null;
    let beforeRev = 0;
    let lastViewKey = '';
    $effect(() => {
      const watchEpoch = watching;
      const state = editSnapshot;
      if (!watchEpoch) {
        lastViewKey = '';
        return;
      }
      const before = Boolean(state?.showBaseline && state.compareMode === 'full');
      if (before && state.beforeAdjustments !== lastBeforeRef) {
        lastBeforeRef = state.beforeAdjustments;
        beforeRev += 1;
      }
      const crop = liveCropOf(state);
      const cropTool = Boolean(state?.cropTool);
      const path = state?.photoPath || null;
      const key = `${watchEpoch}|${path || ''}|${before ? 1 : 0}|${beforeRev}|${cropTool ? 1 : 0}|${crop ? `${crop.left},${crop.top},${crop.right},${crop.bottom}` : ''}`;
      if (key === lastViewKey) return;
      lastViewKey = key;
      const message = { type: 'develop-view', path, before, beforeRev, cropTool, crop };
      if (developViewFrame) cancelAnimationFrame(developViewFrame);
      developViewFrame = requestAnimationFrame(() => {
        developViewFrame = 0;
        if (!disposed && watching) sendToSecond(message);
      });
    });

    $effect(() => {
      if (!watching) return;
      const send = () =>
        sendToSecond({ type: 'look', look: LOOK.map((name) => [name, root.getAttribute(name)]) });
      const observer = new MutationObserver(send);
      observer.observe(root, { attributes: true, attributeFilter: LOOK });
      send();
      return () => observer.disconnect();
    });

    // Compressed preview route: send a tiny notice and let the second window
    // pull raw bytes through `second_window_frame`.
    $effect(() => {
      if (!watching) return;
      return onFrame(({ photoId }) => sendToSecond({ type: 'frame', path: photoId }));
    });
  });

  return () => {
    disposed = true;
    if (developViewFrame) cancelAnimationFrame(developViewFrame);
    stop();
    offSection();
    offEdit();
    offMoved();
    offLibraryData();
    unlistenMain?.();
  };
}

export function watchSecondWindow() {
  const pending = listen?.('second-window://open', ({ payload }) => {
    secondWindow.open = payload;
    if (payload) {
      disconnect ??= connect();
    } else {
      disconnect?.();
      disconnect = null;
    }
  })?.catch(() => null);
  return () => {
    disconnect?.();
    disconnect = null;
    void pending?.then((off) => off?.());
  };
}

export async function toggleSecondWindow() {
  if (toggling) return;
  toggling = true;
  try {
    await invoke('toggle_second_window');
  } catch (error) {
    showToast(String(error), 'error');
  } finally {
    toggling = false;
  }
}
