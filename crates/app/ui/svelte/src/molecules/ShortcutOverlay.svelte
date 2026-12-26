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
  // The shortcuts of Settings in a window of their own, open on `scope`, the
  // section in use.
  import CloseButton from '../atoms/CloseButton.svelte';
  import KeyboardShortcutsSettings from '../organisms/KeyboardShortcutsSettings.svelte';
  import { portal } from '../lib/portal.js';
  import { t } from '../lib/i18n.js';

  let { open = false, scope = 'global', onclose } = $props();
</script>

{#if open}
  <div class="shortcut-scrim" role="presentation" use:portal onclick={onclose}>
    <dialog open class="shortcut-map" aria-label={t('shortcuts.title')} onclick={(event) => event.stopPropagation()}
      onkeydown={(event) => { if (event.key === 'Escape') onclose?.(); }}>
      <header>
        <h2>{t('shortcuts.title')}</h2>
        <CloseButton label={t('common.close')} onclick={onclose} />
      </header>
      <KeyboardShortcutsSettings label={t} embedded initialScope={scope} />
    </dialog>
  </div>
{/if}

<style>
  .shortcut-scrim {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 3);
    display: grid;
    /* From the top: the title stays put as the areas change height. */
    place-items: start center;
    padding: var(--space-2xl) var(--space-md);
    background: var(--modal-scrim);
  }
  .shortcut-map {
    position: static;
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    margin: 0;
    padding: var(--space-md);
    width: min(calc(var(--space-xl) * 34), 100%);
    max-height: calc(100vh - var(--space-xl) * 3);
    color: var(--text);
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--modal-shadow);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
  }
  h2 {
    margin: 0;
    color: var(--text-bright);
    font: 600 var(--fs-lg) var(--sans);
  }
</style>
