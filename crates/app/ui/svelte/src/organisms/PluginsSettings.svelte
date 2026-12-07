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
  import { invoke } from '../../core/tauri.js';
  import Button from '../atoms/Button.svelte';
  import Pill from '../atoms/Pill.svelte';
  import PluginBrowser from './PluginBrowser.svelte';
  let { tr } = $props();
  let open = $state(false);
  let installed = $state([]);
  let error = $state('');
  async function refresh() {
    try { installed = await invoke('plugin_list'); }
    catch (failure) { error = String(failure); }
  }
  $effect(() => { untrack(refresh); });
</script>

<article class="plugins-settings">
  <header><h2>{tr('plugins.title')} <Pill>{tr('plugins.beta')}</Pill></h2><Button variant="secondary" onclick={() => open = true}>{tr('plugins.browse')}</Button></header>
  {#each installed as plugin (plugin.manifest.id)}
    <div class="plugin-row"><b>{plugin.manifest.name}</b><span>{plugin.manifest.version}, {plugin.manifest.license}</span></div>
  {/each}
  {#if !installed.length}<p>{tr('plugins.empty')}</p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</article>
<PluginBrowser {open} {tr} onclose={() => open = false} onchange={refresh} />

<style>
  .plugins-settings { padding: var(--space-md); background: var(--bg-elevated); border: 1px solid var(--border); }
  header { display: flex; align-items: center; justify-content: space-between; gap: var(--space-md); }
  h2 { margin: 0; font-size: var(--fs-sm); }
  .plugin-row { display: flex; flex-wrap: wrap; justify-content: space-between; gap: var(--space-sm); padding: var(--space-md) 0; border-bottom: 1px solid var(--border); font-size: var(--fs-xs); }
  span, p { color: var(--text-muted); font-size: var(--fs-xs); }
  .error { color: var(--error); }
</style>
