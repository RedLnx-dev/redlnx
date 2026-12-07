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
  import { onMount, tick } from 'svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import KeyCap from '../atoms/KeyCap.svelte';
  import { portal } from '../lib/portal.js';
  import {
    executeShortcutAction,
    formatShortcut,
    fuzzyScore,
    getShortcutContext,
    listActions,
    subscribeShortcuts,
  } from '../lib/shortcut-bridge.js';
  import { t } from '../lib/i18n.js';

  let { open = false, onclose } = $props();
  let query = $state('');
  let selected = $state(0);
  let input = $state(null);
  let revision = $state(0);

  onMount(() => subscribeShortcuts((next) => { revision = next; }));
  $effect(() => {
    if (!open) return;
    query = '';
    selected = 0;
    tick().then(() => input?.focus());
  });

  const actions = $derived.by(() => {
    void revision;
    void open;
    const context = getShortcutContext();
    return listActions()
      .filter((action) => action.kind !== 'hold' && (action.context === 'global' || action.context === context))
      .map((action) => ({
        ...action,
        score: fuzzyScore(query, `${t(action.labelKey)} ${formatShortcut(action.shortcut)} ${action.context}`),
      }))
      .filter((action) => Number.isFinite(action.score))
      .sort((left, right) => left.score - right.score || t(left.labelKey).localeCompare(t(right.labelKey)));
  });

  function run(action) {
    if (!action?.enabled) return;
    onclose?.();
    executeShortcutAction(action.id);
  }

  function onKey(event) {
    if (event.key === 'Escape') {
      event.preventDefault();
      onclose?.();
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      selected = Math.min(selected + 1, actions.length - 1);
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      selected = Math.max(selected - 1, 0);
      return;
    }
    if (event.key === 'Enter') {
      event.preventDefault();
      run(actions[selected]);
    }
  }
</script>

{#if open}
  <div class="command-scrim" role="presentation" use:portal onclick={onclose}>
    <dialog open class="command-palette" aria-label={t('shortcuts.paletteTitle')} onclick={(event) => event.stopPropagation()}>
      <header>
        <span>{t('shortcuts.paletteKicker')}</span>
        <CloseButton label={t('common.close')} onclick={onclose} />
      </header>
      <input
        bind:this={input}
        bind:value={query}
        class="command-input"
        type="search"
        placeholder={t('shortcuts.palettePlaceholder')}
        aria-label={t('shortcuts.palettePlaceholder')}
        oninput={() => selected = 0}
        onkeydown={onKey}
      />
      <div class="command-results" role="listbox" aria-label={t('shortcuts.paletteResults')}>
        {#each actions as action, index (action.id)}
          <button
            type="button"
            class:active={selected === index}
            class:disabled={!action.enabled}
            role="option"
            aria-selected={selected === index}
            disabled={!action.enabled}
            onpointerenter={() => selected = index}
            onclick={() => run(action)}
          >
            <span>
              <b>{t(action.labelKey)}</b>
              <small>{t(`shortcuts.contexts.${action.context}`)}</small>
            </span>
            {#if action.shortcut}<KeyCap tone="primary" label={formatShortcut(action.shortcut)} />{/if}
          </button>
        {:else}
          <p>{t('shortcuts.paletteEmpty')}</p>
        {/each}
      </div>
    </dialog>
  </div>
{/if}

<style>
  .command-scrim {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 4);
    display: grid;
    place-items: start center;
    padding: var(--space-xl) var(--space-md);
    background: var(--modal-scrim);
  }
  .command-palette {
    position: static;
    display: grid;
    margin: 0;
    padding: 0;
    width: min(calc(var(--space-xl) * 20), 100%);
    max-height: calc(100vh - var(--space-xl) * 4);
    overflow: hidden;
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
    padding: var(--space-xs) var(--space-sm);
    color: var(--primary);
    border-bottom: 1px solid var(--border);
    font: 700 var(--fs-2xs) var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .command-input {
    width: 100%;
    padding: var(--space-md);
    color: var(--text-bright);
    background: var(--bg-input);
    border: 0;
    border-bottom: 1px solid var(--border);
    border-radius: 0;
    outline: 0;
    font: 600 var(--fs-md) var(--mono);
  }
  .command-input:focus {
    border-bottom-color: var(--primary);
  }
  .command-results {
    display: grid;
    gap: var(--space-3xs);
    padding: var(--space-xs);
    overflow-y: auto;
  }
  .command-results button {
    display: grid;
    grid-template-columns: 1fr auto;
    align-items: center;
    gap: var(--space-sm);
    width: 100%;
    padding: var(--space-xs) var(--space-sm);
    color: var(--text);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius);
    text-align: left;
    cursor: pointer;
  }
  .command-results button.active:not(:disabled) {
    color: var(--text-bright);
    background: var(--primary-bg);
    border-color: var(--primary-border);
  }
  .command-results button.disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .command-results span {
    display: grid;
    gap: var(--space-3xs);
  }
  .command-results b {
    font: 600 var(--fs-sm) var(--mono);
  }
  .command-results small,
  .command-results p {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  .command-results p {
    margin: 0;
    padding: var(--space-md);
    text-align: center;
  }
</style>
