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
  import Checkbox from '../atoms/Checkbox.svelte';
  import {
    readNativeTitleBarEnabled,
    supportsNativeTitleBarSetting,
    writeNativeTitleBarEnabled,
  } from '../lib/settings-bridge.js';

  let { systemInfo, label } = $props();
  let enabled = $state(readNativeTitleBarEnabled());
  let busy = $state(false);
  let error = $state('');
  const available = $derived(supportsNativeTitleBarSetting(systemInfo?.os));

  async function change(event) {
    const next = event.currentTarget.checked;
    busy = true;
    error = '';
    try {
      await writeNativeTitleBarEnabled(next, systemInfo?.os);
      enabled = next;
    } catch (reason) {
      error = label('settings.nativeTitleBarError', { error: String(reason) });
    } finally {
      busy = false;
    }
  }
</script>

{#if available}
  <div class="setting-row">
    <div>
      <b>{label('settings.nativeTitleBar')}</b>
      <small>{error || label('settings.nativeTitleBarDesc')}</small>
    </div>
    <Checkbox checked={enabled} disabled={busy} onchange={change} />
  </div>
{/if}
