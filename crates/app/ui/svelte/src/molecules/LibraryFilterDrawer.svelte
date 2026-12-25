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
  import LibraryCatalogPanel from './LibraryCatalogPanel.svelte';
  import LibrarySmartFilterPanel from './LibrarySmartFilterPanel.svelte';
  import { t } from '../lib/library-bridge.js';
  import { filterDrawer, toggleFilterDrawer } from '../lib/library/filter-drawer.svelte.js';
  import { smartRulesEdit } from '../lib/library/smart-rules-edit.svelte.js';
  import { coreStore } from '../lib/store-bridge.js';

  // The drawer stays open across sections: the catalog panel, which reloads
  // on every library change, is mounted only while Collection is shown.
  const shown = $derived($coreStore.currentSection === 'catalog');

  $effect(() => {
    if (!filterDrawer.open) return;
    const escape = (event) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return;
      toggleFilterDrawer(false);
    };
    window.addEventListener('keydown', escape);
    return () => window.removeEventListener('keydown', escape);
  });
</script>

{#if filterDrawer.open && (!filterDrawer.push || filterDrawer.mode === 'catalog')}
  <button
    type="button"
    class="lib-filter-scrim"
    aria-label={t('common.close')}
    tabindex="-1"
    onclick={() => toggleFilterDrawer(false)}
  ></button>
{/if}

<aside
  id="lib-filter-drawer"
  class="lib-filter-drawer"
  class:catalog={filterDrawer.mode === 'catalog'}
  class:open={filterDrawer.open}
  inert={!filterDrawer.open}
  aria-label={filterDrawer.mode === 'catalog' ? t('catalog.catalogPanelTitle') : t('catalog.filtersTitle')}
>
  {#if filterDrawer.open && filterDrawer.mode === 'catalog' && shown}
    <LibraryCatalogPanel onclose={() => toggleFilterDrawer(false)} />
  {:else if filterDrawer.open && filterDrawer.mode === 'filters'}
    <!-- A rules edit opens on the saved query, not on the form already shown. -->
    {#key `${smartRulesEdit.id}:${filterDrawer.revision}`}
      <LibrarySmartFilterPanel onclose={() => toggleFilterDrawer(false)} />
    {/key}
  {/if}
</aside>

<style>
  .lib-filter-scrim {
    position: absolute;
    inset: 0;
    z-index: var(--z-float);
    padding: 0;
    border: 0;
    background: var(--panel-scrim);
    cursor: default;
  }

  .lib-filter-drawer {
    --drawer-width: min(22rem, 90%);
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: var(--z-float);
    width: var(--drawer-width);
    overflow-y: auto;
    border-left: 1px solid var(--border);
    background: var(--bg-elevated);
    transform: translateX(100%);
    visibility: hidden;
    transition:
      transform var(--dur-drawer-out) var(--ease-out),
      visibility 0s linear var(--dur-drawer-out);
  }
  .lib-filter-drawer.catalog {
    --drawer-width: min(26rem, 90%);
    border-left: 0;
  }
  .lib-filter-drawer.open {
    transform: translateX(0);
    visibility: visible;
    box-shadow: calc(-1 * var(--space-md)) 0 var(--space-xl) color-mix(in srgb, var(--shadow-ink) 65%, transparent);
    transition: transform var(--dur-drawer) var(--ease-drawer);
  }
</style>
