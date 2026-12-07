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
  import LibraryDedupModal from './LibraryDedupModal.svelte';
  import { t } from '../lib/library-bridge.js';
  import { dedupReview, filterDrawer, toggleCatalogDrawer } from '../lib/library/filter-drawer.svelte.js';
  import { importIngress, openImport } from '../lib/library/library-ingress.svelte.js';

  // The foot of the library sidebar: the catalog settings, which open in the
  // drawer beside the grid, and the Import. Side by side as icons; the one
  // pressed, and the one whose panel or window is open, grows and shows its
  // name. Not on hover: a growing button moves the edge under the pointer and
  // the two would trade the hover back and forth.
  const open = $derived(filterDrawer.open && filterDrawer.mode === 'catalog');
</script>

<div class="lib-actions">
  <span class="lib-action" class:grown={open}>
    <Button variant="secondary" block selected={open} aria-pressed={open} onclick={() => toggleCatalogDrawer()}>
      <svg viewBox="0 0 16 16" width="18" height="18" aria-hidden="true">
        <circle cx="8" cy="8" r="4.4" fill="none" stroke="currentColor" stroke-width="1.3" />
        <circle cx="8" cy="8" r="1.5" fill="none" stroke="currentColor" stroke-width="1.1" />
        <path
          d="M8 1.2v1.7M8 13.1v1.7M1.2 8h1.7M13.1 8h1.7M3.2 3.2l1.2 1.2M11.6 11.6l1.2 1.2M12.8 3.2l-1.2 1.2M4.4 11.6l-1.2 1.2"
          fill="none"
          stroke="currentColor"
          stroke-width="2.1"
        />
      </svg>
      <span class="lib-label">{t('catalog.sidebarSettings')}</span>
    </Button>
  </span>
  <span class="lib-action" class:grown={importIngress.open}>
    <Button variant="primary" block selected={importIngress.open} onclick={() => openImport()}>
      <svg viewBox="0 0 16 16" width="18" height="18" aria-hidden="true">
        <path d="M8 2v12M2 8h12" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
      </svg>
      <span class="lib-label">{t('catalog.importAction')}</span>
    </Button>
  </span>
</div>

{#if dedupReview.open}
  <LibraryDedupModal onclose={() => (dedupReview.open = false)} />
{/if}

<style>
  .lib-actions {
    display: flex;
    gap: var(--space-xs);
  }

  /* Squishy: equal halves at rest; pressed, the button takes more room, and
     it keeps twice the room with its label while what it opened is open. */
  .lib-action {
    display: flex;
    flex: 1 1 0;
    min-width: 0;
    transition: flex-grow var(--dur-morph) var(--ease-out);
  }

  .lib-action:has(:focus-visible),
  .lib-action.grown {
    flex-grow: 2;
  }

  .lib-action:active {
    flex-grow: 2.4;
  }

  /* The atom's padding and type, sized for the sidebar (the doubled class
     outweighs the atom's own size rule). */
  .lib-action :global(.kit-btn.kit-btn) {
    gap: 0;
    min-height: var(--space-xl);
    padding: var(--space-3xs) var(--space-sm);
    font-size: var(--fs-sm);
    overflow: hidden;
  }

  .lib-label {
    max-width: 0;
    overflow: hidden;
    opacity: 0;
    white-space: nowrap;
    transition:
      max-width var(--dur-morph) var(--ease-out),
      opacity var(--dur-fade) var(--ease-out),
      margin var(--dur-morph) var(--ease-out);
  }

  .lib-action:active .lib-label,
  .lib-action:has(:focus-visible) .lib-label,
  .lib-action.grown .lib-label {
    max-width: 10rem;
    margin-left: var(--space-xs);
    opacity: 1;
  }
</style>
