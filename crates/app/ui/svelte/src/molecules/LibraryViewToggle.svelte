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
  import { libraryView, setViewMode } from '../lib/library/library-view.svelte.js';
  import { t } from '../lib/library-bridge.js';
  import Button from '../atoms/Button.svelte';

  let { labelled = false } = $props();

  const VIEWS = [
    { mode: 'grid', labelKey: 'catalog.viewAllPhotos' },
    { mode: 'folders', labelKey: 'catalog.viewFolders' },
    { mode: 'collections', labelKey: 'catalog.viewCollections' },
  ];
</script>

<div class="lib-viewtoggle" class:labelled role="group" aria-label={t('catalog.viewLabel')}>
  {#each VIEWS as view (view.mode)}
    <Button
      variant="ghost"
      size="sm"
      selected={libraryView.mode === view.mode}
      aria-label={labelled ? null : t(view.labelKey)}
      aria-pressed={libraryView.mode === view.mode}
      onclick={() => setViewMode(view.mode)}
    >
      {#if view.mode === 'grid'}
        <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
          <rect x="2" y="2" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.3" />
          <rect x="9" y="2" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.3" />
          <rect x="2" y="9" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.3" />
          <rect x="9" y="9" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.3" />
        </svg>
      {:else if view.mode === 'folders'}
        <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
          <path d="M1.5 4.5h5l1.3 1.5h6.7v7.5h-13z" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" />
          <path d="M1.5 4.5V3h4.2l1.2 1.5" fill="none" stroke="currentColor" stroke-width="1.3" />
        </svg>
      {:else}
        <svg viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
          <rect x="2" y="2" width="8" height="8" rx="1" fill="none" stroke="currentColor" stroke-width="1.3" />
          <path d="M6 12h6V6M9 14h5V9" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
        </svg>
      {/if}
      {#if labelled}<span>{t(view.labelKey)}</span>{/if}
    </Button>
  {/each}
</div>

<style>
  .lib-viewtoggle {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
  }

  /* A 4K panel at desktop scaling still reports a wide viewport: the labelled
     row grows there so the views stay readable from a normal distance. */
  @media (min-width: 150rem) {
    .labelled :global(.kit-btn) {
      padding: var(--space-sm) var(--space-md);
      font-size: var(--fs-sm);
    }

    .labelled :global(.kit-btn svg) {
      width: 1.25rem;
      height: 1.25rem;
    }
  }
</style>
