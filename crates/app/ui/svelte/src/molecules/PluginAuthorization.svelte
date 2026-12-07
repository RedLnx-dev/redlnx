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
  import { invoke } from '../../core/tauri.js';
  import PluginConsent from './PluginConsent.svelte';
  let { tr } = $props();
  let pending = $state(null);
  let busy = $state(false);
  let error = $state('');
  let finishConsent;
  let authorizing = false;
  export async function authorize(selections) {
    if (authorizing) return false;
    if (!selections.length) return true;
    authorizing = true;
    error = '';
    try {
      const installed = await invoke('plugin_list');
      for (const selection of selections) {
        const plugin = installed.find((plugin) => plugin.manifest.id === selection.plugin_id);
        if (!plugin) { error = tr('plugins.missing', { id: selection.plugin_id }); return false; }
        if (plugin.consented) continue;
        pending = plugin;
        const accepted = await new Promise((resolve) => { finishConsent = resolve; });
        if (!accepted) return false;
        plugin.consented = true;
      }
      return true;
    } catch (failure) { error = String(failure); return false; }
    finally { authorizing = false; }
  }
  function dismiss() {
    if (busy) return;
    pending = null;
    finishConsent?.(false);
    finishConsent = null;
  }
  async function approve() {
    busy = true;
    try {
      await invoke('plugin_consent', { pluginId: pending.manifest.id, manifestHash: pending.manifest_hash });
      pending = null;
      finishConsent?.(true);
      finishConsent = null;
    } catch (failure) { error = String(failure); }
    finally { busy = false; }
  }
</script>

{#if error}<p class="error" role="alert">{error}</p>{/if}
<PluginConsent plugin={pending} {tr} {busy} onaccept={approve} onclose={dismiss} />

<style>
  .error { color: var(--error); font-size: var(--fs-xs); }
</style>
