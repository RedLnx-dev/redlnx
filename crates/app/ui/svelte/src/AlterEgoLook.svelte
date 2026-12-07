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
  import { basename } from '../../shared/path.js';
  import { manualEdit, selectReadable } from './lib/store-bridge.js';
  import { loadStyleLook, clearStyleLook, getStyleLookInfo } from '../../features/manual-edit/api.js';
  import { t } from './lib/i18n.js';
  import { showToast } from '../../shared/toast.js';
  import Button from './atoms/Button.svelte';
  import DropTile from './atoms/DropTile.svelte';
  import Tooltip from './atoms/Tooltip.svelte';
  import { listen } from './lib/library-bridge.js';

  let { showLabel = true } = $props();

  const hasPhotoSlice = selectReadable((state) => !!state.adjustments);
  const lookSlice = selectReadable((state) => state.styleLook);
  const hasPhoto = $derived($hasPhotoSlice);
  const look = $derived($lookSlice);
  const lookName = $derived(look ? basename(look.path) : '');
  const metaText = $derived.by(() => {
    if (!look) return '';
    const loaded = (look.scenes || []).filter((s) => s.cubeLoaded).length;
    return loaded < look.sceneCount
      ? t('manualEdit.alterEgo.activePartial', { loaded, count: look.sceneCount })
      : t('manualEdit.alterEgo.active', { count: look.sceneCount });
  });

  let busy = $state(false);
  let pendingPath = $state('');

  getStyleLookInfo()
    .then((info) => {
      if (info && !manualEdit.getState().styleLook) manualEdit.setStyleLook(info);
    })
    .catch(() => {});

  async function loadLook() {
    const dialog = window.__TAURI__?.dialog;
    if (!dialog?.open) {
      showToast('Tauri dialog plugin unavailable', 'error');
      return;
    }
    let picked;
    try {
      picked = await dialog.open({
        multiple: false,
        directory: false,
        filters: [{ name: t('manualEdit.alterEgo.dialogTitle'), extensions: ['json'] }],
      });
    } catch (err) {
      showToast(String(err), 'error');
      return;
    }
    const path = typeof picked === 'string' ? picked : picked?.path;
    if (!path) return;
    pendingPath = path;
  }

  // A look document dropped on the window while this is on screen is the one
  // to load; the tile lights up while the drag is over it.
  let root = $state(null);
  let dragging = $state(false);
  $effect(() => {
    if (typeof listen !== 'function') return;
    const shown = () => root?.offsetParent != null;
    const handlers = {
      'tauri://drag-enter': () => (dragging = shown()),
      'tauri://drag-leave': () => (dragging = false),
      'tauri://drag-drop': (event) => {
        dragging = false;
        const dropped = (event?.payload?.paths || []).find((path) => /\.json$/i.test(path));
        if (dropped && shown() && hasPhoto && !look) pendingPath = dropped;
      },
    };
    let disposed = false;
    const unlisteners = [];
    for (const [name, handler] of Object.entries(handlers)) {
      listen(name, handler).then((dispose) => {
        if (disposed) dispose();
        else unlisteners.push(dispose);
      });
    }
    return () => {
      disposed = true;
      unlisteners.forEach((dispose) => dispose());
    };
  });

  async function applyLook() {
    if (!pendingPath || busy) return;
    busy = true;
    try {
      const info = await loadStyleLook(pendingPath);
      manualEdit.setStyleLook(info);
      pendingPath = '';
      showToast(t('manualEdit.alterEgo.loadedToast', { count: info.sceneCount }), 'success');
    } catch (err) {
      showToast(String(err), 'error');
    } finally {
      busy = false;
    }
  }

  async function clearLook() {
    busy = true;
    try {
      await clearStyleLook();
      manualEdit.setStyleLook(null);
      showToast(t('manualEdit.alterEgo.clearedToast'), 'info');
    } catch (err) {
      showToast(String(err), 'error');
    } finally {
      busy = false;
    }
  }
</script>

<div class="manual-edit-field" bind:this={root}>
  {#if showLabel}<span class="manual-edit-field-label">{t('manualEdit.alterEgo.label')}</span>{/if}
  <div class="ae-row">
    {#if pendingPath}
      <span class="ae-name" title={pendingPath}>{basename(pendingPath)}</span>
      <Button size="sm" variant="primary" disabled={busy} onclick={applyLook}>{t('manualEdit.stylePacks.apply')}</Button>
      <Button size="sm" variant="ghost" disabled={busy} onclick={() => (pendingPath = '')}>{t('common.close')}</Button>
    {:else if look}
      <Tooltip text={look.path} placement="bottom">
        <span class="ae-name">{lookName}</span>
      </Tooltip>
      <span class="ae-meta">{metaText}</span>
      <Button size="sm" variant="ghost" disabled={busy} onclick={clearLook}>
        {t('manualEdit.alterEgo.clear')}
      </Button>
    {:else}
      <DropTile label={t('manualEdit.alterEgo.load')} armed={dragging} disabled={!hasPhoto || busy} onclick={loadLook} />
    {/if}
  </div>
</div>

<style>
  .ae-row {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
  }
  .ae-name {
    overflow: hidden;
    color: var(--text);
    font-size: var(--fs-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ae-meta {
    flex: none;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
</style>
