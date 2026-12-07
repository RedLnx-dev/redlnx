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
  import CloseButton from '../atoms/CloseButton.svelte';
  import KeyCap from '../atoms/KeyCap.svelte';
  import KeyboardMap from './KeyboardMap.svelte';
  import { portal } from '../lib/portal.js';
  import { openSettingsAt } from '../lib/settings-anchor.js';
  import {
    formatShortcut,
    getShortcutContext,
    listActions,
    subscribeShortcuts,
  } from '../lib/shortcut-bridge.js';
  import { t } from '../lib/i18n.js';

  let { open = false, onclose } = $props();
  let revision = $state(0);
  onMount(() => subscribeShortcuts((next) => { revision = next; }));

  const context = $derived.by(() => {
    void revision;
    void open;
    return getShortcutContext();
  });

  const groups = $derived.by(() => {
    void revision;
    const actions = listActions().filter((action) => action.shortcut && (action.context === 'global' || action.context === context));
    return ['global', context]
      .filter((value, index, values) => values.indexOf(value) === index)
      .map((value) => ({ context: value, actions: actions.filter((action) => action.context === value) }))
      .filter((group) => group.actions.length);
  });

  function editShortcuts() {
    onclose?.();
    openSettingsAt('shortcuts');
  }
</script>

{#if open}
  <div class="shortcut-scrim" role="presentation" use:portal onclick={onclose}>
    <dialog open class="shortcut-map" aria-label={t('shortcuts.title')} onclick={(event) => event.stopPropagation()}>
      <header>
        <div>
          <span>{t('shortcuts.mapKicker')}</span>
          <h2>{t('shortcuts.title')}</h2>
        </div>
        <CloseButton label={t('common.close')} onclick={onclose} />
      </header>
      <div class="shortcut-board">
        <KeyboardMap {context} />
      </div>
      <div class="shortcut-groups">
        {#each groups as group (group.context)}
          <article>
            <h3>{t(`shortcuts.contexts.${group.context}`)}</h3>
            <div>
              {#each group.actions as action (action.id)}
                <p><span>{t(action.labelKey)}</span><KeyCap label={formatShortcut(action.shortcut)} /></p>
              {/each}
            </div>
          </article>
        {/each}
      </div>
      <footer>
        <span>{t('shortcuts.mapHint')}</span>
        <Button variant="primary" size="sm" onclick={editShortcuts}>{t('shortcuts.editSettings')}</Button>
      </footer>
    </dialog>
  </div>
{/if}

<style>
  .shortcut-scrim {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 3);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }
  .shortcut-map {
    position: static;
    margin: 0;
    padding: 0;
    width: min(calc(var(--space-xl) * 28), 100%);
    max-height: calc(100vh - var(--space-xl) * 2);
    overflow-y: auto;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--modal-shadow);
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-md);
    border-bottom: 1px solid var(--border);
  }
  header span {
    color: var(--primary);
    font: 700 var(--fs-2xs) var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  h2 {
    margin: var(--space-3xs) 0 0;
    color: var(--text-bright);
    font: 600 var(--fs-lg) var(--sans);
  }
  .shortcut-board {
    padding: var(--space-md) var(--space-md) 0;
  }
  .shortcut-groups {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(calc(var(--space-xl) * 7), 1fr));
    gap: var(--space-sm);
    padding: var(--space-md);
  }
  article {
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  h3 {
    margin: 0;
    padding: var(--space-xs) var(--space-sm);
    color: var(--primary);
    background: var(--bg-input);
    border-bottom: 1px solid var(--border);
    font: 700 var(--fs-xs) var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  article div {
    display: grid;
  }
  p {
    display: grid;
    grid-template-columns: 1fr auto;
    align-items: center;
    gap: var(--space-sm);
    margin: 0;
    padding: var(--space-xs) var(--space-sm);
    color: var(--text);
    border-bottom: 1px solid var(--border);
    font-size: var(--fs-xs);
  }
  p:last-child {
    border-bottom: 0;
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-xs) var(--space-md);
    color: var(--text-muted);
    border-top: 1px solid var(--border);
    font-size: var(--fs-2xs);
  }
</style>
