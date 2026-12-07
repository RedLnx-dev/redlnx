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

import { elements } from '../../core/dom.js';
import { lastDir, rememberDir } from '../../core/last-dir.js';
import { BATCH_PHOTO_EXTENSIONS, state } from '../../core/state.js';
import { invoke, listen, tauriApi } from '../../core/tauri.js';
import { escapeHtml } from '../../shared/html.js';
import { basename, dirname, extension } from '../../shared/path.js';
import { showToast } from '../../shared/toast.js';
import { uniquePaths } from '../../shared/utils.js';
import { t } from '../../i18n/index.js';

const SOURCE_SCOPE = 'batch.source';

// Folder->state photo-load controller: the only writer of the selection state
// (selectedFolders, foundFiles, thumbnails) the Svelte Batch island re-reads
// on redlnx:batch-data. The island renders itself and runs its own genre
// detection through the bridge.
export function createPostSelectionController({
  updateHomeSection,
  updateOnboardingState
}) {
  async function handleSelectFolder() {
    try {
      const result = await invoke('select_folder', { startDir: lastDir(SOURCE_SCOPE) });
      if (result) {
        rememberDir(SOURCE_SCOPE, result);
        await loadPhotosFromFolders([result], { replaceSelection: true });
      }
    } catch (error) {
      showToast(t('post.selectFolderError'), 'error');
      console.error(error);
    }
  }

  async function handleSelectFolders() {
    try {
      const folders = await invoke('select_folders', { startDir: lastDir(SOURCE_SCOPE) });
      if (folders && folders.length > 0) {
        rememberDir(SOURCE_SCOPE, folders[0]);
        await loadPhotosFromFolders(folders, { replaceSelection: false });
      }
    } catch (error) {
      showToast(t('post.selectFoldersError'), 'error');
      console.error(error);
    }
  }

  async function loadPhotosFromFolders(inputPaths, options = {}) {
    const { replaceSelection = false } = options;
    const normalized = uniquePaths(inputPaths.filter(Boolean));

    if (normalized.length === 0) return;

    const mergedFolders = replaceSelection
      ? normalized
      : uniquePaths([...state.selectedFolders, ...normalized]);

    state.selectedFolders = mergedFolders;
    state.selectedFolder = mergedFolders[0] || null;
    renderSelectedFolders();

    const files = await invoke('find_photos_in_folders', { folderPaths: mergedFolders });
    state.foundFiles = files;

    if (state.foundFiles.length === 0) {
      state.photoThumbnails = {};
      state.thumbnailRequestId = Number(state.thumbnailRequestId || 0) + 1;
      state.postPreviewVisibleCount = 32;
      showToast(t('post.noBatchPhotosInSelectedPaths'), 'warning');
      return;
    }

    loadPhotoThumbnails();
    showToast(t('post.readyBatchPhotosFromFolders', { files: state.foundFiles.length, folders: state.selectedFolders.length }), 'success');
  }

  function renderSelectedFolders() {
    if (!elements.selectedFolderPath || !elements.selectedFoldersList) return;

    if (state.selectedFolders.length === 0) {
      elements.selectedFolderPath.textContent = '';
      elements.selectedFolderPath.title = '';
      elements.selectedFolderPath.classList.add('hidden');
      elements.selectedFoldersList.innerHTML = '';
      return;
    }

    elements.selectedFolderPath.classList.remove('hidden');
    elements.selectedFolderPath.textContent = state.selectedFolders.length === 1
      ? state.selectedFolders[0]
      : t('post.foldersSelected', { count: state.selectedFolders.length });
    elements.selectedFolderPath.title = state.selectedFolders.join('\n');
    elements.selectedFoldersList.innerHTML = state.selectedFolders
      .slice(0, 8)
      .map((folder) => `<div class="folder-chip" title="${folder}">${basename(folder)}</div>`)
      .join('');

    if (state.selectedFolders.length > 8) {
      elements.selectedFoldersList.innerHTML += `<div class="folder-chip">${escapeHtml(t('common.moreCount', { count: state.selectedFolders.length - 8 }))}</div>`;
    }
  }

  function updatePhotosStats() {
    if (!elements.photosStats) return;

    const extCounts = new Map();
    state.foundFiles.slice(0, 500).forEach((file) => {
      const ext = (extension(file) || 'raw').toUpperCase();
      extCounts.set(ext, (extCounts.get(ext) || 0) + 1);
    });
    const extSummary = Array.from(extCounts.entries())
      .sort((a, b) => b[1] - a[1])
      .slice(0, 3)
      .map(([ext, count]) => `${ext} ${count}`)
      .join(', ') || '--';

    const activeStyle = state.availableStyles.find((style) => style.id === state.selectedStyleId);

    elements.photosStats.innerHTML = `
      <span class="stat">${escapeHtml(t('post.photosCount', { count: state.foundFiles.length }))}</span>
      <span class="stat">${escapeHtml(t('post.foldersCount', { count: state.selectedFolders.length }))}</span>
      <span class="stat">${activeStyle ? escapeHtml(activeStyle.name) : escapeHtml(t('post.selectStyle'))}</span>
      <span class="stat">${escapeHtml(t('post.maxQuality'))}</span>
      <span class="stat">${extSummary}</span>
    `;

    updateOnboardingState();
    updateHomeSection();
  }

  function clearSelectedFolders() {
    state.selectedFolder = null;
    state.selectedFolders = [];
    state.foundFiles = [];
    state.photoThumbnails = {};
    state.photoContext = { genre: null, confidence: 0, tags: [] };
    state.thumbnailRequestId = Number(state.thumbnailRequestId || 0) + 1;
    state.postPreviewVisibleCount = 32;

    renderSelectedFolders();
    if (elements.photosPreview) {
      elements.photosPreview.innerHTML = '';
    }
    if (elements.photosPreviewActions) {
      elements.photosPreviewActions.innerHTML = '';
    }
    if (elements.photosStats) {
      elements.photosStats.innerHTML = '';
    }
    updateOnboardingState();
    updateHomeSection();
    showToast(t('post.folderSelectionCleared'), 'info');
  }

  function setupDropZone() {
    if (!elements.dropZone) return;

    const zone = elements.dropZone;
    setupNativeDropListener(zone);

    const activate = (event) => {
      event.preventDefault();
      event.stopPropagation();
      zone.classList.add('drag-over');
    };

    const deactivate = (event) => {
      event.preventDefault();
      event.stopPropagation();
      zone.classList.remove('drag-over');
    };

    zone.addEventListener('dragenter', activate);
    zone.addEventListener('dragover', activate);
    zone.addEventListener('dragleave', deactivate);

    zone.addEventListener('click', handleSelectFolders);
    zone.addEventListener('keydown', (event) => {
      if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault();
        handleSelectFolders();
      }
    });

    zone.addEventListener('drop', async (event) => {
      deactivate(event);
      await handleDroppedPaths(extractPathsFromDrop(event));
    });
  }

  function extractPathsFromDrop(event) {
    const paths = [];

    const uriList = event.dataTransfer?.getData('text/uri-list') || '';
    if (uriList) {
      uriList
        .split(/\r?\n/)
        .map((line) => line.trim())
        .filter((line) => line && !line.startsWith('#'))
        .forEach((uri) => {
          if (uri.startsWith('file://')) {
            pushDroppedPath(paths, uri);
          }
        });
    }

    const plainText = event.dataTransfer?.getData('text/plain') || '';
    if (plainText) {
      plainText
        .split(/\r?\n/)
        .map((value) => value.trim())
        .filter(Boolean)
        .forEach((value) => {
          if (value.startsWith('file://')) {
            pushDroppedPath(paths, value);
          } else if (value.startsWith('/')) {
            pushDroppedPath(paths, value);
          } else if (/^[A-Za-z]:[\\/]/.test(value)) {
            pushDroppedPath(paths, value);
          }
        });
    }

    Array.from(event.dataTransfer?.items || []).forEach((item) => {
      if (item.kind !== 'file') return;
      const maybeFile = item.getAsFile?.();
      const filePath = maybeFile?.path || '';
      if (filePath) {
        pushDroppedPath(paths, filePath);
      }
    });

    Array.from(event.dataTransfer?.files || []).forEach((file) => {
      const filePath = file.path || '';
      if (!filePath) return;

      const ext = extension(filePath);
      if (BATCH_PHOTO_EXTENSIONS.has(ext)) {
        pushDroppedPath(paths, dirname(filePath));
      } else {
        pushDroppedPath(paths, filePath);
      }
    });

    return uniquePaths(paths);
  }

  async function handleDroppedPaths(inputPaths) {
    const paths = uniquePaths((inputPaths || []).map(normalizeDroppedPath).filter(Boolean));
    const explicitPhotoFiles = paths.filter(isBatchPhotoPath);

    if (paths.length === 0) {
      showToast(t('post.dropReadFailed'), 'warning');
      return;
    }

    if (explicitPhotoFiles.length === paths.length) {
      loadExplicitPhotoPaths(explicitPhotoFiles, { replaceSelection: false });
    } else {
      await loadPhotosFromFolders(paths, { replaceSelection: false });
    }

    // Drop-driven loads bypass the app.js onBatchAction wrapper, which echoes
    // redlnx:batch-data only for the island's buttons; echo it so a drop
    // refreshes the BatchWizard island.
    window.dispatchEvent(new CustomEvent('redlnx:batch-data'));
  }

  function loadExplicitPhotoPaths(photoPaths, options = {}) {
    const { replaceSelection = false } = options;
    const normalizedFiles = uniquePaths((photoPaths || []).filter(isBatchPhotoPath));
    if (normalizedFiles.length === 0) return;

    const droppedFolders = uniquePaths(normalizedFiles.map((path) => dirname(path)).filter(Boolean));
    const mergedFolders = replaceSelection
      ? droppedFolders
      : uniquePaths([...state.selectedFolders, ...droppedFolders]);

    state.selectedFolders = mergedFolders;
    state.selectedFolder = mergedFolders[0] || dirname(normalizedFiles[0]) || null;
    state.foundFiles = normalizedFiles;

    renderSelectedFolders();
    loadPhotoThumbnails();
    showToast(t('post.readyDroppedBatchPhotos', { count: state.foundFiles.length }), 'success');
  }

  function pushDroppedPath(paths, value) {
    const normalized = normalizeDroppedPath(value);
    if (normalized) {
      paths.push(normalized);
    }
  }

  function normalizeDroppedPath(value) {
    let path = String(value || '').trim();
    if (!path) return '';

    if (/^file:/i.test(path)) {
      try {
        const parsed = new URL(path);
        const host = parsed.hostname || '';
        if (host && host !== 'localhost') {
          return '';
        }
        path = decodeURIComponent(parsed.pathname || '');
      } catch (_) {
        try {
          path = decodeURIComponent(path.replace(/^file:\/\//i, ''));
        } catch (_) {
          path = path.replace(/^file:\/\//i, '');
        }
      }
    }

    if (/^\/[A-Za-z]:[\\/]/.test(path)) {
      path = path.slice(1);
    }

    return path;
  }

  function isBatchPhotoPath(path) {
    return BATCH_PHOTO_EXTENSIONS.has(extension(path));
  }

  function extractPathsFromNativePayload(payload) {
    if (Array.isArray(payload)) {
      return payload.map(normalizeDroppedPath).filter(Boolean);
    }
    if (Array.isArray(payload?.paths)) {
      return payload.paths.map(normalizeDroppedPath).filter(Boolean);
    }
    if (payload?.path) {
      return [normalizeDroppedPath(payload.path)].filter(Boolean);
    }
    return [];
  }

  async function setupNativeDropListener(zone) {
    const acceptsNativeDrop = () =>
      state.currentSection === 'post' ||
      (state.currentSection === 'packs' && Boolean(document.querySelector('.styles-apply')?.offsetParent));

    const handleNativePayload = async (payload) => {
      if (!acceptsNativeDrop()) return;
      const type = String(payload?.type || '').toLowerCase();

      if (type === 'over' || type === 'enter' || type === 'hover') {
        zone.classList.add('drag-over');
        return;
      }

      if (type === 'drop' || (!type && extractPathsFromNativePayload(payload).length > 0)) {
        zone.classList.remove('drag-over');
        await handleDroppedPaths(extractPathsFromNativePayload(payload));
        return;
      }

      zone.classList.remove('drag-over');
    };

    const candidates = [
      {
        module: tauriApi?.webviewWindow,
        getters: ['getCurrentWebviewWindow', 'getCurrentWindow', 'getCurrent']
      },
      {
        module: tauriApi?.window,
        getters: ['getCurrentWindow', 'getCurrent']
      }
    ];

    for (const candidate of candidates) {
      const module = candidate.module;
      if (!module) continue;

      try {
        for (const getterName of candidate.getters) {
          const getter = module?.[getterName];
          if (typeof getter !== 'function') continue;

          const appWindow = getter();
          if (!appWindow) continue;

          const listenerMethod = typeof appWindow.onDragDropEvent === 'function'
            ? 'onDragDropEvent'
            : typeof appWindow.onFileDropEvent === 'function'
              ? 'onFileDropEvent'
              : null;
          if (!listenerMethod) continue;

          state.nativeDropUnlisten = await appWindow[listenerMethod](async (event) => {
            await handleNativePayload(event?.payload || {});
          });
          return;
        }
      } catch (_) {
        continue;
      }
    }

    if (typeof listen === 'function') {
      const unlisteners = [];
      const register = async (eventName, handler) => {
        try {
          const unlisten = await listen(eventName, handler);
          if (typeof unlisten === 'function') {
            unlisteners.push(unlisten);
          }
        } catch (_) {
          // Ignore missing native drag events on older builds.
        }
      };

      await register('tauri://drag-enter', () => zone.classList.add('drag-over'));
      await register('tauri://drag-leave', () => zone.classList.remove('drag-over'));
      await register('tauri://drag-drop', async (event) => {
        await handleNativePayload(event?.payload || {});
      });
      await register('tauri://file-drop-hover', () => zone.classList.add('drag-over'));
      await register('tauri://file-drop-cancelled', () => zone.classList.remove('drag-over'));
      await register('tauri://file-drop', async (event) => {
        await handleNativePayload(event?.payload || {});
      });

      if (unlisteners.length > 0) {
        state.nativeDropUnlisten = () => {
          unlisteners.forEach((unlisten) => unlisten());
        };
      }
    }
  }

  function loadPhotoThumbnails() {
    // Reset the thumbnail cache + bump the request id so the Batch island re-reads
    // a clean slate; the island owns the actual thumbnail render now.
    state.photoThumbnails = {};
    state.thumbnailRequestId = Number(state.thumbnailRequestId || 0) + 1;
    state.postPreviewVisibleCount = 32;
  }

  function loadPhotosFromFileList(files, sourceLabel = '') {
    const photos = uniquePaths((files || []).filter(Boolean)).filter((path) =>
      BATCH_PHOTO_EXTENSIONS.has(extension(path).toLowerCase())
    );
    if (photos.length === 0) {
      showToast(t('post.noBatchPhotosInSelectedPaths'), 'warning');
      return;
    }
    state.selectedFolders = sourceLabel ? [sourceLabel] : [];
    state.selectedFolder = sourceLabel || null;
    renderSelectedFolders();
    state.foundFiles = photos;
    loadPhotoThumbnails();
    showToast(t('post.readyBatchPhotosFromFolders', { files: photos.length, folders: 1 }), 'success');
  }

  window.addEventListener('redlnx:batch-photo-list', (event) => {
    const paths = event?.detail?.paths;
    if (!Array.isArray(paths) || paths.length === 0) return;
    loadPhotosFromFileList(paths, event?.detail?.label || '');
    window.dispatchEvent(new CustomEvent('redlnx:batch-data'));
  });

  return {
    clearSelectedFolders,
    handleSelectFolder,
    handleSelectFolders,
    loadPhotoThumbnails,
    loadPhotosFromFileList,
    loadPhotosFromFolders,
    renderSelectedFolders,
    setupDropZone,
    updatePhotosStats
  };
}
