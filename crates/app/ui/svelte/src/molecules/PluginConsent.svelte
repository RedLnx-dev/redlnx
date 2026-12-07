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
  import ModalShell from './ModalShell.svelte';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  let { plugin, tr, busy = false, onaccept, onclose } = $props();
</script>

<ModalShell open={Boolean(plugin)} overlayClass="plugin-consent-overlay" dialogClass="plugin-consent-dialog" label={tr('plugins.consentTitle')} {onclose} usePortal>
  {#if plugin}
    <header><h2>{plugin.manifest.name}, {plugin.manifest.version}</h2><CloseButton label={tr('common.close')} disabled={busy} onclick={onclose} /></header>
    <p>{tr('plugins.consentMessage', { license: plugin.manifest.license })}</p>
    <p>{tr('plugins.consentUnsigned')}</p>
    <footer><Button variant="ghost" disabled={busy} onclick={onclose}>{tr('common.cancel')}</Button><Button variant="primary" disabled={busy} onclick={onaccept}>{tr('plugins.allowRun')}</Button></footer>
  {/if}
</ModalShell>

<style>
  :global(.plugin-consent-overlay) { position: fixed; inset: 0; z-index: var(--z-modal); display: grid; place-items: center; padding: var(--space-lg); background: var(--modal-scrim); }
  :global(.plugin-consent-dialog) { width: min(34rem, 100%); padding: var(--space-lg); background: var(--bg-elevated); border: 1px solid var(--border-light); box-shadow: var(--brut-shadow); }
  header, footer { display: flex; justify-content: space-between; align-items: center; gap: var(--space-sm); }
  h2 { margin: 0; font-size: var(--fs-md); }
  p { color: var(--text-muted); font-size: var(--fs-sm); line-height: 1.5; }
</style>
