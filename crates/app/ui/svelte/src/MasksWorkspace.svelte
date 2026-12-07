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
  import MasksPanel from './MasksPanel.svelte';
  import Button from './atoms/Button.svelte';
  import { manualEditStore } from './lib/store-bridge.js';
  import { t } from './lib/i18n.js';
</script>

{#key $manualEditStore?.photoPath}
  <svelte:boundary onerror={(error) => console.error('[masks] panel failed', error)}>
    <MasksPanel />
    {#snippet failed(error, reset)}
      <div class="mask-panel-error" role="alert">
        <span>{t('manualEdit.masks.panelFailed')}</span>
        <Button size="sm" variant="ghost" onclick={reset}>{t('manualEdit.masks.retryPanel')}</Button>
      </div>
    {/snippet}
  </svelte:boundary>
{/key}

<style>
  .mask-panel-error { display: grid; gap: var(--space-xs); padding: var(--space-sm); color: var(--text-muted); font: var(--fs-xs) / 1.4 var(--mono); }
</style>
