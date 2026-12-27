<!--
  RedLnx - 2026 - Read the manifesto : https://redlnx.dev
  Agpl3 - © Daniele Di Egidio


                   ▄
                   █   ▄
                  █▀  ▄▀
                ▄██▒▄▄█
               ▄███▄▄███▄▄
     ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
       ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
         ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
            ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
           ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
           ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
          ████▀▀▒▒▒▒▒▀██▄
         ██▀▀       ▒▒▒███
        ▀▀              ▀▀█

     "The old world is dying, and the new world struggles to be born: now is the time of monsters."
     A. Gramsci

-->

<script>
  import { photoEdit, manualEdit } from './lib/store-bridge.js';
  import LrSeamToggle from './LrSeamToggle.svelte';
  import PasteSettingsModal from './molecules/PasteSettingsModal.svelte';
  import { portal } from './lib/portal.js';
  import { watchFloating } from './lib/floating-layer.js';
  import { menuReveal } from './lib/menu-reveal.js';
  import { registerShortcutHandler } from './lib/shortcut-bridge.js';
  import { t } from './lib/i18n.js';
  import { showToast } from '../../shared/toast.js';
  import { loadXmpSidecar, mergePasteSettings } from '../../features/manual-edit/api.js';
  import { resetPhoto as onResetPhoto } from './lib/reset-photo.js';
  import { saveDevelopNow } from '../../features/manual-edit/autosave.js';
  import { getClipboard, loadPasteGroups, subscribeClipboard, subscribeClipboardHistory } from '../../features/settings-clipboard.js';
  import { copyActiveSettings } from './lib/copy-active-settings.js';
  import { isInverted, toggleFilmNegative } from './lib/film-negative.svelte.js';
  import { announcePaste } from './lib/status-echo.js';
  import { prepareAiDenoiseAfterPaste } from './lib/ai-denoise-prepare.js';
  import { openVariantPrompt } from './lib/photo-variants.svelte.js';
  import { renderVersionInfo } from './manual-edit-photo-info.js';

  let { onexport } = $props();

  const hasPhoto = $derived(!!photoEdit.adjustments);
  const renderInfo = $derived(renderVersionInfo(photoEdit));

  let open = $state(false);
  let root = $state(null);
  let panel = $state(null);
  let hasClipboard = $state(!!getClipboard());
  let pasteOpen = $state(false);
  let pasteMode = $state('paste');
  let pasteBusy = $state(false);
  let controls = [];

  $effect(() => subscribeClipboard((clip, pending) => (hasClipboard = !!clip && !pending)));
  $effect(() => subscribeClipboardHistory((history) => { controls = history.controls || []; }));

  // Copy asks what it carries, once; the paste shortcut then applies it
  // without asking. The menu row keeps the options dialog.
  async function onCopySettings() {
    if (await copyActiveSettings()) {
      pasteMode = 'copy';
      pasteOpen = true;
    }
  }

  function onPasteSettings() {
    if (!hasClipboard || !manualEdit.getState().adjustments) return;
    pasteMode = 'paste';
    pasteOpen = true;
  }

  function onPasteDirect() {
    if (!hasClipboard || !manualEdit.getState().adjustments || pasteBusy) return;
    const groups = loadPasteGroups();
    if (!groups.length) {
      onPasteSettings();
      return;
    }
    pasteMode = 'paste';
    void onPasteConfirm(groups);
  }

  async function onPasteConfirm(groups) {
    if (pasteMode === 'copy') {
      pasteOpen = false;
      return;
    }
    const clip = getClipboard();
    const session = manualEdit.getState();
    const dest = session.adjustments;
    if (!clip || !dest) {
      pasteOpen = false;
      return;
    }
    pasteBusy = true;
    try {
      const merged = await mergePasteSettings(dest, clip.adjustments, groups, session.photoPath);
      if (manualEdit.getState().photoPath !== session.photoPath || manualEdit.getState().activeVariantId !== session.activeVariantId) throw new Error(t('manualEdit.pasteSettings.photoChanged'));
      manualEdit.setAdjustments(merged, { glide: true });
      prepareAiDenoiseAfterPaste(clip.adjustments, groups, [session.photoPath]);
      announcePaste(groups, controls, 1);
      pasteOpen = false;
    } catch (err) {
      showToast(String(err), 'error');
    } finally {
      pasteBusy = false;
    }
  }

  $effect(() => {
    const cleanups = [
      registerShortcutHandler('develop.copySettings', {
        enabled: () => Boolean(manualEdit.getState().adjustments),
        run: onCopySettings,
      }),
      registerShortcutHandler('develop.pasteSettings', {
        enabled: () => hasClipboard && Boolean(manualEdit.getState().adjustments),
        run: onPasteDirect,
      }),
      registerShortcutHandler('develop.saveXmp', {
        enabled: () => Boolean(manualEdit.getState().adjustments),
        run: onSave,
      }),
      registerShortcutHandler('develop.resetXmp', {
        enabled: () => Boolean(manualEdit.getState().adjustments),
        run: onResetXmp,
      }),
      registerShortcutHandler('develop.filmNegative', {
        enabled: () => Boolean(manualEdit.getState().adjustments),
        run: onFilmNegative,
      }),
      registerShortcutHandler('develop.resetPhoto', {
        enabled: () => Boolean(manualEdit.getState().adjustments),
        run: onResetPhoto,
      }),
      registerShortcutHandler('global.dismiss', {
        when: () => open,
        run: () => { open = false; },
      }),
    ];
    return () => cleanups.forEach((cleanup) => cleanup());
  });

  $effect(() => {
    if (!open) return;
    const onDown = (e) => {
      if (root && !root.contains(e.target) && !panel?.contains(e.target)) open = false;
    };
    document.addEventListener('pointerdown', onDown, true);
    return () => {
      document.removeEventListener('pointerdown', onDown, true);
    };
  });

  $effect(() => {
    if (!open || !root || !panel) return;
    return watchFloating(root, panel, 'right-end');
  });

  function run(action) {
    open = false;
    action();
  }

  const onFilmNegative = () => toggleFilmNegative().catch((error) => showToast(String(error), 'error'));

  async function onSave() {
    if (!manualEdit.getState().adjustments) return;
    try {
      const result = await saveDevelopNow();
      if (result?.kind === 'variant') {
        showToast(t('manualEdit.variants.saved'), 'success');
        return;
      }
      if (result?.path) showToast(t('manualEdit.toast.xmpSaved', { path: result.path }), 'success');
    } catch (err) {
      showToast(String(err), 'error', { persistent: true });
    }
  }

  async function onResetXmp() {
    try {
      manualEdit.setAdjustments(
        await loadXmpSidecar(),
        { glide: true },
        manualEdit.ADJUSTMENTS_FROM_DISK,
      );
    } catch (err) {
      showToast(String(err), 'error');
    }
  }


</script>

<div class="me-menu" bind:this={root}>
  <button
    class="me-menu-trigger"
    type="button"
    aria-haspopup="menu"
    aria-expanded={open}
    aria-label={t('manualEdit.menu.label')}
    onclick={() => (open = !open)}
  >
    <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
      <circle cx="8" cy="3" r="1.4" fill="currentColor" />
      <circle cx="8" cy="8" r="1.4" fill="currentColor" />
      <circle cx="8" cy="13" r="1.4" fill="currentColor" />
    </svg>
  </button>

  {#if open}
    <div
      bind:this={panel}
      class="me-menu-panel"
      role="menu"
      use:portal
      transition:menuReveal
    >
      <button
        class="btn-ghost btn-small"
        type="button"
        disabled={!hasPhoto}
        onclick={() => run(onSave)}
      >
        {photoEdit.activeVariantId
          ? t('manualEdit.variants.save')
          : t('manualEdit.toolbar.saveXmp')}
      </button>
      <button
        class="btn-ghost btn-small"
        type="button"
        disabled={!hasPhoto}
        onclick={() => run(() => onexport?.())}
      >
        {t('post.exportAction')}
      </button>
      <button
        class="btn-ghost btn-small"
        type="button"
        disabled={!hasPhoto}
        onclick={() => run(onCopySettings)}
        aria-keyshortcuts="Control+Shift+C"
      >
        {t('manualEdit.pasteSettings.copy')}
      </button>
      <button
        class="btn-ghost btn-small"
        type="button"
        disabled={!hasPhoto || !hasClipboard}
        onclick={() => run(onPasteSettings)}
        aria-keyshortcuts="Control+Shift+V"
      >
        {t('manualEdit.pasteSettings.paste')}
      </button>
      <!-- Second way in for the variants, because the first one is the right-click
           on the photo's own cell and the tray can be closed. -->
      <button
        class="btn-ghost btn-small"
        type="button"
        disabled={!hasPhoto}
        onclick={() => run(() => openVariantPrompt('create'))}
      >
        {t('manualEdit.variants.new')}
      </button>
      <button
        class="btn-ghost btn-small"
        class:me-menu-on={isInverted(photoEdit)}
        type="button"
        role="menuitemcheckbox"
        aria-checked={isInverted(photoEdit)}
        disabled={!hasPhoto}
        onclick={() => run(onFilmNegative)}
      >
        {t('manualEdit.panels.filmNegative')}
      </button>
      <button
        class="btn-ghost btn-small"
        type="button"
        disabled={!hasPhoto}
        onclick={() => run(onResetXmp)}
      >
        {t('manualEdit.toolbar.resetToXmp')}
      </button>
      <button
        class="btn-ghost btn-small"
        type="button"
        disabled={!hasPhoto}
        onclick={() => run(onResetPhoto)}
      >
        {t('manualEdit.toolbar.resetPhoto')}
      </button>

      <div class="me-menu-sep"></div>

      <LrSeamToggle />
      {#if renderInfo.older}
        <div class="me-menu-sep"></div>
        <p class="me-menu-render">
          {t('manualEdit.chrome.renderVersionChanged', {
            saved: renderInfo.saved,
            current: renderInfo.current,
          })}
        </p>
      {/if}
    </div>
  {/if}
</div>

<PasteSettingsModal
  open={pasteOpen}
  mode={pasteMode}
  targetCount={1}
  busy={pasteBusy}
  onconfirm={onPasteConfirm}
  oncancel={() => (pasteOpen = false)}
/>

<style>
  .me-menu {
    position: relative;
  }

  .me-menu-trigger {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-2xs);
    background: var(--overlay-chip-bg);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius);
    color: var(--overlay-chip-text);
    cursor: pointer;
  }

  .me-menu-trigger:hover {
    color: var(--primary);
    border-color: var(--primary);
  }

  .me-menu-panel {
    position: fixed;
    top: 0;
    left: 0;
    z-index: var(--z-float);
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    min-width: 240px;
    padding: var(--space-xs);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--tooltip-shadow);
  }

  .me-menu-panel :global(button) {
    width: 100%;
    justify-content: flex-start;
    text-align: left;
  }

  .me-menu-panel :global(.lrseam) {
    flex-direction: column;
    align-items: stretch;
  }

  .me-menu-on {
    color: var(--primary);
    border-color: var(--primary);
  }

  .me-menu-sep {
    border-top: 1px solid var(--border);
  }

  .me-menu-render {
    margin: 0;
    padding: var(--space-2xs) var(--space-xs);
    color: var(--warning);
    font-size: var(--fs-2xs);
    line-height: 1.35;
  }

</style>
