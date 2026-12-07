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
  import { onMount } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import Modal from '../molecules/Modal.svelte';
  import { invoke, listen, t, showToast } from '../lib/settings-bridge.js';
  import { catalogFolder, openCatalog, restartApp } from '../lib/catalog-folder.svelte.js';
  import { openSettingsAt } from '../lib/settings-anchor.js';
  import { securityBlocks, securityFixKey, watchSecurityBlocks } from '../lib/system-check.svelte.js';
  import { openLogsFolder } from '../lib/toast-store.svelte.js';

  let { lang } = $props();
  let open = $state(false);
  let kind = $state('unavailable');
  let restarting = $state(false);
  const tr = (key, params) => { void lang; return t(key, params); };
  // A store from a newer RedLnx, one another RedLnx holds, or one another
  // user account owns fails the same way after every restart: the way out is
  // another catalog. A server that security software refused opens once it
  // is allowed, and a full disk once space is freed: a restart retries.
  const retryable = $derived(kind === 'unavailable' || kind === 'blocked' || kind === 'space');
  const elsewhere = $derived(kind === 'newer' || kind === 'busy' || kind === 'owner');
  const title = $derived({
    newer: 'settings.libraryNewerTitle',
    busy: 'settings.libraryBusyTitle',
    owner: 'settings.libraryOwnerTitle',
    blocked: 'settings.libraryBlockedTitle',
    space: 'settings.librarySpaceTitle',
  }[kind] ?? 'settings.libraryRestartTitle');
  const message = $derived({
    newer: 'settings.libraryNewerBody',
    busy: 'settings.libraryBusyBody',
    owner: 'settings.libraryOwnerBody',
    blocked: 'settings.libraryBlockedBody',
    space: 'settings.librarySpaceBody',
  }[kind] ?? 'settings.libraryRestartBody');
  // The OS steps for what refused the server, when the OS said which.
  const block = $derived(kind === 'blocked' ? securityBlocks.list.find((entry) => entry.feature === 'catalog') : null);
  const fix = $derived(securityFixKey(block));

  // A disk gone under the open catalog: said without a dialog, since the
  // work on screen stays readable until the restart.
  function disconnected() {
    showToast(tr('settings.catalogDisconnected'), 'error', {
      title: tr('settings.libraryRestartKicker'),
      persistent: true,
      action: tr('settings.libraryRestartNow'),
      onaction: () => restartApp().catch(() => showToast(tr('settings.libraryRestartFailed'), 'error', { persistent: true })),
    });
  }

  const show = (failure) => {
    if (failure === 'disconnected') return disconnected();
    kind = failure;
    open = true;
    if (failure === 'blocked') watchSecurityBlocks();
  };

  onMount(() => {
    let disposed = false;
    let unlisten;
    async function subscribe() {
      if (!listen || !invoke) return;
      unlisten = await listen('library-store-failed', (event) => show(event.payload));
      if (disposed) {
        unlisten();
        return;
      }
      const failed = await invoke('library_store_failed');
      if (!disposed && failed) show(failed);
    }
    subscribe().catch((error) => console.error('Catalog status unavailable', error));
    return () => { disposed = true; unlisten?.(); };
  });

  async function restart() {
    if (restarting) return;
    restarting = true;
    try {
      await invoke('repair_library_and_restart');
    } catch (error) {
      console.error('Catalog restart failed', error);
      showToast(tr('settings.libraryRestartFailed'), 'error', { persistent: true });
      restarting = false;
    }
  }

  // The catalog dialogs and Settings sit under this one: it closes first.
  function leave(next) {
    open = false;
    next();
  }
</script>

<Modal
  {open}
  variant="squircle"
  tone="primary"
  kicker={tr('settings.libraryRestartKicker')}
  title={tr(title)}
  confirmLabel={tr('settings.libraryRestartNow')}
  cancelLabel={tr('common.close')}
  onconfirm={retryable ? restart : undefined}
  oncancel={() => { open = false; }}
>
  {#snippet body()}
    <div class="lines">
      <p>{tr(message)}</p>
      {#if fix}<p>{tr(fix)}</p>{/if}
      <div class="ways">
        {#if elsewhere}
          <Button variant="secondary" size="sm" onclick={() => leave(openCatalog)}>{tr('settings.catalogOpen')}</Button>
          <Button variant="secondary" size="sm" onclick={() => leave(() => (catalogFolder.creating = true))}>{tr('settings.catalogNew')}</Button>
          <Button variant="ghost" size="sm" onclick={() => leave(() => openSettingsAt('storage'))}>{tr('nav.settings')}</Button>
        {/if}
        <Button variant="ghost" size="sm" onclick={openLogsFolder}>{tr('common.openLogs')}</Button>
      </div>
    </div>
  {/snippet}
</Modal>

<style>
  .lines {
    display: grid;
    gap: var(--space-sm);
  }

  .ways {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-xs);
  }
</style>
