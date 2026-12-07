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
  import BrandMark from '../atoms/BrandMark.svelte';
  import FolderIcon from '../atoms/FolderIcon.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import EditDialog from './EditDialog.svelte';
  import { t } from '../lib/library-bridge.js';

  // What the Import takes, one tile per kind of thing dropped, the same marks
  // the source tree uses; the two rules worth knowing sit underneath.
  let { open = false, onclose } = $props();

  const TILES = [
    ['folder', 'catalog.importHelpFolderTitle', 'catalog.importHelpFolder'],
    ['catalog', 'catalog.importHelpCatalogTitle', 'catalog.importHelpCatalog'],
    ['lrcat', 'catalog.importHelpLrcatTitle', 'catalog.importHelpLrcat'],
    ['photos', 'catalog.importHelpPhotosTitle', 'catalog.importHelpPhotos'],
  ];
</script>

<EditDialog {open} title={t('catalog.importHelpTitle')} medium {onclose}>
  <div class="help-tiles">
    {#each TILES as [tile, titleKey, bodyKey] (tile)}
      <section class="help-tile">
        <h3>
        <span class="help-icon" class:mark={tile === 'catalog'} aria-hidden="true">
          {#if tile === 'folder'}
            <FolderIcon size={26} />
            <span class="help-badge"><MenuIcon name="develop" size={13} /></span>
          {:else if tile === 'catalog'}
            <BrandMark />
          {:else if tile === 'lrcat'}
            <MenuIcon name="batch" size={26} />
          {:else}
            <svg viewBox="0 0 12 12" width="26" height="26">
              <rect x="0.9" y="2.1" width="10.2" height="7.8" rx="1.2" fill="none" stroke="currentColor" stroke-width="0.9" />
              <circle cx="4.2" cy="5" r="0.9" fill="currentColor" />
              <path d="M2 9.2l2.7-2.6 2 1.9 1.6-1.5 1.7 2.2z" fill="currentColor" />
            </svg>
          {/if}
        </span>
        {t(titleKey)}
        </h3>
        <p>{t(bodyKey)}</p>
      </section>
    {/each}
  </div>
  <ul class="help-rules">
    <li>{t('catalog.importHelpAlready')}</li>
    <li>{t('catalog.importHelpPrivate')}</li>
  </ul>
</EditDialog>

<style>
  .help-tiles {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-sm);
  }

  .help-tile {
    display: grid;
    align-content: start;
    gap: var(--space-xs);
    padding: var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }

  .help-tile h3 {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    margin: 0;
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.2 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .help-icon {
    position: relative;
    display: inline-flex;
    flex: none;
    color: var(--primary);
  }

  .help-icon.mark {
    width: calc(var(--space-lg) * 1.3);
    height: calc(var(--space-lg) * 1.3);
    color: var(--text-bright);
  }

  .help-badge {
    position: absolute;
    right: calc(var(--space-2xs) * -1);
    bottom: calc(var(--space-3xs) * -1);
    display: inline-flex;
    border-radius: var(--radius-pill);
    background: var(--bg-subtle);
    color: var(--primary);
  }

  .help-tile p {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    line-height: 1.45;
  }

  .help-rules {
    display: grid;
    gap: var(--space-2xs);
    margin: var(--space-md) 0 0;
    padding: var(--space-sm) 0 0;
    border-top: 1px solid var(--border);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    line-height: 1.45;
    list-style: none;
  }
</style>
