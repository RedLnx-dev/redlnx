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
  import { collectionColorToken } from '../lib/collection-style.js';
  import { t } from '../lib/library-bridge.js';
  import { dndTarget, libraryDrag } from '../lib/library/library-dnd.svelte.js';
  import { WORKSPACE_PREFIX, startOrganizing } from '../lib/library/library-workspace.svelte.js';

  // An empty workspace shows where it fills from: the photos area becomes
  // its drop target, and the first drop replaces it with the photos.
  let { workspace } = $props();

  const key = $derived(WORKSPACE_PREFIX + workspace.id);
  const armed = $derived(libraryDrag.kind === 'folder' || libraryDrag.kind === 'collection');
</script>

<div class="ws-drop-stage">
  <div
    class="ws-drop"
    class:armed
    class:over={libraryDrag.overKey === key}
    use:dndTarget={{ key, label: workspace.name }}
  >
    <span class="ws-drop-name">
      {#if collectionColorToken(workspace.color)}
        <span class="ws-drop-dot" style:background={collectionColorToken(workspace.color)}></span>
      {/if}
      {workspace.name}
    </span>
    <span class="ws-drop-hint">{t('catalog.workspaceDropHint')}</span>
    <Button variant="secondary" size="sm" onclick={() => startOrganizing(workspace.id)}>
      {t('catalog.workspaceAddContent')}
    </Button>
  </div>
</div>

<style>
  .ws-drop-stage {
    position: absolute;
    inset: 0;
    z-index: 2;
    display: flex;
    padding: var(--space-md);
    background: var(--bg);
  }

  .ws-drop {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    border: 2px dashed var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg);
    color: var(--text-muted);
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .ws-drop.armed {
    border-color: var(--text-muted);
  }

  .ws-drop.over {
    border-style: solid;
    border-color: var(--primary);
    background: var(--primary-bg);
  }

  .ws-drop-name {
    display: inline-flex;
    align-items: center;
    gap: var(--space-xs);
    color: var(--text-bright);
    font: 700 var(--fs-lg) / 1.2 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .ws-drop-dot {
    width: var(--space-sm);
    height: var(--space-sm);
    border-radius: var(--radius-pill);
  }

  .ws-drop-hint {
    font: 500 var(--fs-sm) / 1.4 var(--mono);
  }
</style>
