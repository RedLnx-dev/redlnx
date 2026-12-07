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

// Filmstrip copy/paste. Copy reads the open photo from the store (unsaved
// edits); paste onto the open photo also goes through the store, whose
// autosave would overwrite a batch sidecar write.

import { basename } from '../../shared/path.js';
import { aiDenoisePrepareChoice, pastesAiDenoise, prepareAiDenoiseAfterPaste } from './ai-denoise-prepare.js';
import { copyActiveSettings } from './copy-active-settings.js';
import { isFilmstripCopy, isLiveFilmstripTarget } from './filmstrip-scope.js';
import { t } from './i18n.js';
import { isEditablePhoto } from './library/photo-menu.js';
import { refreshVariants } from './photo-variants.svelte.js';
import { keyboardCaptured, registerShortcutHandler } from './shortcut-bridge.js';
import { announcePaste } from './status-echo.js';
import { manualEdit } from './store-bridge.js';
import {
  copySettings,
  cycleClipboard,
  getClipboard,
  loadPasteGroups,
  subscribeClipboard,
  subscribeClipboardHistory,
} from '../../features/settings-clipboard.js';
import {
  mergePasteSettings,
  pasteSettingsBatch,
  readPhotoSettings,
} from '../../features/manual-edit/api.js';
import { showToast } from '../../shared/toast.js';
import { clearStatus, reportWorking } from '../../shared/status-bus.js';
import { userFacingError, userMessage } from '../../shared/user-error.js';

/// `scope` reads the rows a paste lands on, `variants` the open photo's copies
/// and `element` the tray's root element.
export function createFilmstripPaste({ scope, variants, element }) {
  const paste = $state({
    hasClipboard: !!getClipboard(),
    targets: [],
    open: false,
    // 'copy' asks what the fresh copy carries; 'paste' is the options dialog.
    mode: 'paste',
    busy: false,
    report: null,
  });
  let controls = [];
  const canPaste = () => paste.hasClipboard && scope().length > 0;

  $effect(() => subscribeClipboard((clip, pending) => (paste.hasClipboard = !!clip && !pending)));
  $effect(() => subscribeClipboardHistory((history) => { controls = history.controls || []; }));

  // The question is asked once, when copying; every paste then applies the
  // answer without asking.
  function openCopy() {
    paste.targets = [];
    paste.report = null;
    paste.mode = 'copy';
    paste.open = true;
  }

  async function copyActive() {
    if (await copyActiveSettings()) openCopy();
  }

  async function copyFrom(asset) {
    if (isLiveFilmstripTarget(asset, manualEdit.getState())) {
      await copyActive();
      return;
    }
    try {
      const variant = variants().find((row) => row.variantId === asset.variant_id);
      const adjustments = variant?.adjustments ||
        await readPhotoSettings(asset.path, isFilmstripCopy(asset) ? asset.variant_id : null);
      await copySettings(adjustments, asset.path);
      const name = basename(asset.path);
      showToast(t('manualEdit.pasteSettings.copied', { name }), 'info');
      openCopy();
    } catch (error) {
      showToast(userMessage(error, t('manualEdit.pasteSettings.copyFailed'), 'copy'), 'error');
    }
  }

  function openPaste(targets) {
    const list = (targets || []).filter(isEditablePhoto);
    if (!paste.hasClipboard || !list.length) return;
    paste.targets = list;
    paste.report = null;
    paste.mode = 'paste';
    paste.open = true;
  }

  function close() {
    paste.open = false;
    paste.report = null;
  }

  // `source` pastes settings other than the clipboard's.
  async function confirm(groups, source = getClipboard()?.adjustments) {
    if (paste.mode === 'copy') {
      close();
      return;
    }
    if (!source || paste.busy) return;
    paste.busy = true;
    try {
      const session = manualEdit.getState();
      const openPath = session.photoPath;
      const isLive = (asset) => isLiveFilmstripTarget(asset, session);
      const live = paste.targets.some(isLive);
      const batch = paste.targets.filter((asset) => !isLive(asset));
      if (live) {
        const dest = session.adjustments;
        if (dest) {
          const merged = await mergePasteSettings(dest, source, groups, openPath);
          if (manualEdit.getState().photoPath !== openPath || manualEdit.getState().activeVariantId !== session.activeVariantId) throw userFacingError(t('manualEdit.pasteSettings.photoChanged'));
          manualEdit.setAdjustments(merged, {
            glide: true,
          });
        }
      }
      const paths = paste.targets.map((asset) => asset.path);
      if (!batch.length) {
        prepareAiDenoiseAfterPaste(source, groups, paths);
        announcePaste(groups, controls, paths.length);
        close();
        return;
      }
      // Thousands of sidecars take seconds and the call reports no progress.
      reportWorking(t('statusbar.pasting', { count: batch.length }), { indeterminate: true });
      let report;
      try {
        report = await pasteSettingsBatch(
          batch.map((asset) => ({
            id: String(asset.asset_id),
            path: asset.path,
            variant_id: isFilmstripCopy(asset) ? asset.variant_id : undefined,
          })),
          source,
          groups,
        );
      } finally {
        clearStatus();
      }
      // The open photo lists its copies with their settings; re-read them.
      if (batch.some((asset) => asset.path === openPath)) void refreshVariants();
      if (live) report = { ...report, applied: report.applied + 1 };
      paste.report = report;
      if (report.applied) prepareAiDenoiseAfterPaste(source, groups, paths);
      if (!report.failed && !report.skipped_stale && !report.skipped_abstain) {
        announcePaste(groups, controls, paths.length);
        close();
      } else paste.open = true;
    } catch (err) {
      showToast(userMessage(err, t('manualEdit.pasteSettings.pasteFailed'), 'paste'), 'error');
    } finally {
      paste.busy = false;
    }
  }

  async function pasteDirect() {
    if (!canPaste() || paste.busy) return;
    const groups = loadPasteGroups();
    // A first paste that turns AI denoise on asks where it should be paid.
    const ask = pastesAiDenoise(getClipboard()?.adjustments, groups) && !aiDenoisePrepareChoice();
    if (!groups.length || ask) { openPaste(scope()); return; }
    paste.targets = scope().filter(isEditablePhoto);
    paste.report = null;
    paste.mode = 'paste';
    await confirm(groups);
  }

  // The open photo's Sensor Denoise alone, onto the marked photos.
  async function pasteAiDenoise() {
    const adjustments = manualEdit.getState().adjustments;
    if (!adjustments?.ai_denoise?.enabled || paste.busy) return;
    paste.targets = scope().filter(isEditablePhoto);
    paste.report = null;
    paste.mode = 'paste';
    await confirm(['detail/ai_denoise'], adjustments);
  }

  $effect(() => {
    const available = () => !keyboardCaptured(element());
    const cycle = (step) => cycleClipboard(step).catch((error) => showToast(userMessage(error, t('manualEdit.clipboard.failed'), 'clipboard'), 'error'));
    const cleanups = [
      registerShortcutHandler('develop.pasteDirect', { when: available, enabled: () => canPaste() && !paste.busy, run: pasteDirect }),
      registerShortcutHandler('develop.previousCopy', { when: available, enabled: () => paste.hasClipboard && !paste.busy, run: () => cycle(-1) }),
      registerShortcutHandler('develop.nextCopy', { when: available, enabled: () => paste.hasClipboard && !paste.busy, run: () => cycle(1) }),
    ];
    return () => cleanups.forEach((cleanup) => cleanup());
  });

  return { paste, canPaste, copyActive, copyFrom, openPaste, close, confirm, pasteDirect, pasteAiDenoise };
}
