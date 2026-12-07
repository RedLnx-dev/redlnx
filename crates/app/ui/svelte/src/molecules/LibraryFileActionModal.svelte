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
  import { basename } from '../../shared/path.js';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import ModalShell from './ModalShell.svelte';
  import {
    libraryRelocateApply,
    libraryRelocatePreview,
    libraryRemoveFromCatalog,
    selectFolder,
    t,
  } from '../lib/library-bridge.js';

  let { open = false, mode = 'relocate', targets = [], onclose, onapplied } = $props();
  let directory = $state('');
  let preview = $state(null);
  let busy = $state(false);
  let error = $state('');
  let revision = 0;

  const assetIds = $derived(targets.map((target) => String(target.asset_id)));
  const title = $derived(
    t(mode === 'relocate' ? 'catalog.relocateTitle' : 'catalog.removeCatalogTitle', {
      count: targets.length,
    }),
  );

  $effect(() => {
    if (!open) return;
    void targets;
    void mode;
    revision += 1;
    directory = '';
    preview = null;
    error = '';
    busy = false;
  });

  async function chooseDirectory() {
    const selected = await selectFolder();
    if (!selected) return;
    directory = selected;
    preview = null;
    error = '';
    const current = revision;
    busy = true;
    try {
      const result = await libraryRelocatePreview(assetIds, directory);
      if (current === revision) preview = result;
    } catch (failure) {
      if (current === revision) error = String(failure);
    } finally {
      if (current === revision) busy = false;
    }
  }

  async function applyRelocate() {
    if (!directory || !preview?.matches?.length) return;
    busy = true;
    error = '';
    try {
      const result = await libraryRelocateApply(assetIds, directory);
      onapplied?.(result);
      onclose?.();
    } catch (failure) {
      error = String(failure);
    } finally {
      busy = false;
    }
  }

  async function removeFromCatalog() {
    busy = true;
    error = '';
    try {
      const result = await libraryRemoveFromCatalog(assetIds);
      onapplied?.(result);
      onclose?.();
    } catch (failure) {
      error = String(failure);
    } finally {
      busy = false;
    }
  }
</script>

<ModalShell
  {open}
  overlayClass="library-file-action-overlay"
  dialogClass="library-file-action"
  labelledby="library-file-action-title"
  {onclose}
  closeOnBackdrop={!busy}
  closeOnEscape={!busy}
  usePortal
>
  <header>
    <div>
      <p>{t('catalog.missingKicker')}</p>
      <h2 id="library-file-action-title">{title}</h2>
    </div>
    <CloseButton label={t('common.close')} disabled={busy} onclick={onclose} />
  </header>

  <div class="body">
    {#if mode === 'relocate'}
      <p>{t('catalog.relocateHint')}</p>
      <Button variant="secondary" disabled={busy} onclick={chooseDirectory}>
        {directory ? t('catalog.relocateChooseAgain') : t('catalog.relocateChoose')}
      </Button>
      {#if directory}<p class="path" >{directory}</p>{/if}
      {#if preview}
        <p>
          {t('catalog.relocatePreview', {
            matched: preview.matches.length,
            unmatched: preview.unmatched.length,
          })}
        </p>
        {#if preview.matches.length}
          <ul>
            {#each preview.matches.slice(0, 5) as match (match.variant_id || match.asset_id)}
              <li>
                <span>{basename(match.new_path)}</span>
                <small>{match.match_kind}</small>
              </li>
            {/each}
          </ul>
        {/if}
      {/if}
    {:else}
      <p>{t('catalog.removeCatalogHint', { count: targets.length })}</p>
      <p>{t('catalog.removeCatalogKeepsFiles')}</p>
    {/if}
    {#if error}<p class="error">{error}</p>{/if}
  </div>

  <footer>
    <Button variant="ghost" disabled={busy} onclick={onclose}>{t('common.cancel')}</Button>
    {#if mode === 'relocate'}
      <Button
        variant="primary"
        disabled={busy || !preview?.matches?.length}
        onclick={applyRelocate}
      >
        {busy ? t('common.working') : t('catalog.relocateAction')}
      </Button>
    {:else}
      <Button variant="danger" disabled={busy} onclick={removeFromCatalog}>
        {busy ? t('common.working') : t('catalog.removeCatalogAction')}
      </Button>
    {/if}
  </footer>
</ModalShell>

<style>
  :global(.library-file-action-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.library-file-action) {
    width: min(calc(var(--space-xl) * 18), calc(100vw - var(--space-xl)));
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
  }

  header,
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-sm);
  }

  header {
    border-bottom: 1px solid var(--border);
  }

  header p,
  header h2,
  .body p {
    margin: 0;
  }

  header p {
    color: var(--warning);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  header h2 {
    margin-top: var(--space-3xs);
    color: var(--text-bright);
    font-size: var(--fs-md);
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    padding: var(--space-sm);
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .path,
  li span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .path {
    color: var(--text);
    font-family: var(--mono);
  }

  ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    justify-content: space-between;
    gap: var(--space-xs);
    color: var(--text);
  }

  li small {
    flex: none;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
  }

  .error {
    color: var(--error);
  }

  footer {
    justify-content: flex-end;
    border-top: 1px solid var(--border);
  }
</style>
