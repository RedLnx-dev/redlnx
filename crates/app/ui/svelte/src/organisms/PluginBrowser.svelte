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
  import { untrack } from 'svelte';
  import { invoke, listen } from '../../core/tauri.js';
  import ModalShell from '../molecules/ModalShell.svelte';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import Pill from '../atoms/Pill.svelte';
  let { open = false, tr, onclose, onchange } = $props();
  let tab = $state('curated');
  let index = $state(null);
  let installed = $state([]);
  let busy = $state(false);
  let error = $state('');
  let progress = $state(null);
  $effect(() => {
    if (!open) return;
    untrack(async () => {
      busy = true;
      error = '';
      try { [index, installed] = await Promise.all([invoke('plugin_browser_index'), invoke('plugin_list')]); }
      catch (failure) { error = String(failure); }
      finally { busy = false; }
    });
  });
  $effect(() => {
    if (!open) return;
    let stopped = false;
    let stop;
    listen('plugin-install-progress', (event) => { progress = event.payload; }).then((release) => { if (stopped) release(); else stop = release; });
    return () => { stopped = true; stop?.(); };
  });
  async function install(args) {
    busy = true;
    error = '';
    progress = null;
    try {
      await invoke('plugin_install', args);
      installed = await invoke('plugin_list');
      onchange?.();
    } catch (failure) { error = String(failure); }
    finally { busy = false; progress = null; }
  }
  async function importFolder() {
    try { const folder = await invoke('select_folder'); if (folder) await install({ folder }); }
    catch (failure) { error = String(failure); }
  }
  function source(url) {
    if (/^https?:\/\//.test(url)) window.__TAURI__?.opener?.openUrl(url).catch((failure) => { error = String(failure); });
  }
</script>

<ModalShell {open} overlayClass="plugin-browser-overlay" dialogClass="plugin-browser-dialog" label={tr('plugins.title')} onclose={() => { if (!busy) onclose?.(); }} usePortal>
  <header><h2>{tr('plugins.title')} <Pill>{tr('plugins.beta')}</Pill></h2><CloseButton label={tr('common.close')} disabled={busy} onclick={onclose} /></header>
  <nav aria-label={tr('plugins.title')}>
    <Button variant="ghost" selected={tab === 'curated'} onclick={() => tab = 'curated'}>{tr('plugins.curated')}</Button>
    <Button variant="ghost" selected={tab === 'community'} onclick={() => tab = 'community'}>{tr('plugins.community')}</Button>
  </nav>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if index?.fetch_error}<p class="muted" role="status">{tr('plugins.indexOffline')}</p>{/if}
  {#if busy}<p class="muted" role="status">{progress ? tr('plugins.installProgress', { percent: progress.total ? Math.round(100 * progress.bytes / progress.total) : 0 }) : tr('common.loading')}</p>{/if}
  <div class="browser-list">
    {#if tab === 'curated'}
      {#each index?.plugins || [] as plugin (plugin.id)}
        {@const found = installed.some((item) => item.manifest.id === plugin.id)}
        <article>
          <div><b>{plugin.name}</b><span>{plugin.version}, {plugin.license}, {tr(plugin.image_format === 'png8' ? 'plugins.png8' : 'plugins.png16')}</span></div>
          <Button variant="ghost" onclick={() => source(plugin.source_url)}>{tr('plugins.source')}</Button>
          {#if found}<Pill>{tr('plugins.installed')}</Pill>{:else}<Button variant="secondary" disabled={busy} onclick={() => install({ pluginId: plugin.id })}>{tr('plugins.install')}</Button>{/if}
        </article>
      {/each}
    {:else}
      {#each index?.community || [] as plugin (plugin.source_url)}
        <article><b>{plugin.name}</b><Button variant="ghost" onclick={() => source(plugin.source_url)}>{tr('plugins.source')}</Button></article>
      {/each}
      <Button variant="secondary" disabled={busy} onclick={importFolder}>{tr('plugins.installFolder')}</Button>
    {/if}
  </div>
</ModalShell>

<style>
  :global(.plugin-browser-overlay) { position: fixed; inset: 0; z-index: var(--z-modal); display: grid; place-items: center; padding: var(--space-lg); background: var(--modal-scrim); }
  :global(.plugin-browser-dialog) { width: min(56rem, 100%); max-height: 85vh; overflow: auto; padding: var(--space-lg); background: var(--bg-elevated); border: 1px solid var(--border-light); box-shadow: var(--brut-shadow); }
  header, nav { display: flex; justify-content: space-between; align-items: center; gap: var(--space-sm); margin-bottom: var(--space-md); }
  nav { justify-content: flex-start; border-bottom: 1px solid var(--border); padding-bottom: var(--space-sm); }
  h2 { margin: 0; font-size: var(--fs-md); }
  .browser-list { display: grid; gap: var(--space-md); }
  article { display: flex; align-items: center; gap: var(--space-sm); padding: var(--space-sm) 0; border-bottom: 1px solid var(--border); }
  article div { display: grid; gap: var(--space-xs); margin-right: auto; }
  article span, .muted { color: var(--text-muted); font-size: var(--fs-xs); }
  .error { color: var(--error); font-size: var(--fs-xs); }
</style>
