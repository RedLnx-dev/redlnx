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
  import Button from '../atoms/Button.svelte';
  import TrainHelpModal from './TrainHelpModal.svelte';
  import { dndTarget, libraryDrag } from '../lib/library/library-dnd.svelte.js';
  import { t } from '../lib/train-bridge.js';

  // Where Train takes its sources: folders and collections dragged from the
  // sidebar, folders and catalogs from the file manager, land here (`key`);
  // another catalog and a JPG folder are picked from it, and it opens what
  // training means. `compact` once something has been dropped.
  let { key, compact = false, onlrcat, onjpg } = $props();

  let helpOpen = $state(false);
  const armed = $derived(libraryDrag.kind === 'folder' || libraryDrag.kind === 'collection');
</script>

<div
  class="train-drop"
  class:compact
  class:armed
  class:over={libraryDrag.overKey === key}
  use:dndTarget={{ key, label: t('train.dropTitle') }}
>
  <svg viewBox="0 0 16 16" width={compact ? 18 : 32} height={compact ? 18 : 32} aria-hidden="true">
    <path d="M8 2.5v8M4.5 7 8 10.5 11.5 7M3 13.5h10" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
  <span class="train-drop-title">{t('train.dropTitle')}</span>
  <span class="train-drop-help">
    <Button variant="secondary" onclick={() => (helpOpen = true)}>
      <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
        <circle cx="8" cy="8" r="6.2" fill="none" stroke="currentColor" stroke-width="1.2" />
        <path d="M6.3 6.2a1.8 1.8 0 1 1 2.5 1.7c-.5.2-.8.6-.8 1.1v.4" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
        <circle cx="8" cy="11.4" r=".75" fill="currentColor" />
      </svg>
      {t('train.helpOpen')}
    </Button>
  </span>
  <span class="train-drop-more">
    <Button size="sm" variant="ghost" onclick={onlrcat}>{t('train.sourceLrcat')}</Button>
    <Button size="sm" variant="ghost" onclick={onjpg}>{t('train.sourceJpg')}</Button>
  </span>
</div>

<TrainHelpModal open={helpOpen} onclose={() => (helpOpen = false)} />

<style>
  .train-drop {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    min-height: calc(var(--space-xl) * 6);
    padding: var(--space-lg);
    border: 2px dashed var(--border-light);
    border-radius: var(--radius-lg);
    color: var(--text-muted);
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .train-drop.compact {
    flex: none;
    flex-direction: row;
    min-height: 0;
    padding: var(--space-sm) var(--space-md);
  }

  .train-drop.armed {
    border-color: var(--text-muted);
  }

  .train-drop.armed.over {
    border-style: solid;
    border-color: var(--primary);
    background: var(--primary-bg);
    color: var(--primary);
  }

  .train-drop-title {
    color: var(--text-bright);
    font: 700 var(--fs-lg) / 1.2 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .compact .train-drop-title {
    font-size: var(--fs-sm);
  }

  .train-drop-help {
    margin: var(--space-xs) 0;
  }

  .compact .train-drop-help {
    margin: 0;
  }

  .train-drop-more {
    display: flex;
    gap: var(--space-2xs);
  }

  .compact .train-drop-more {
    margin-left: auto;
  }
</style>
