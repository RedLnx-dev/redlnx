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
    t,
    libraryPrepareLrcatSync,
    libraryApplyLrcatSync,
    libraryCancelLrcatSync,
    libraryUndoLastLrcatSync,
  } from '../lib/library-bridge.js';
  import { catalogImportError } from '../lib/library/catalog-import.svelte.js';

  let { open, source = null, onclose, onapplied } = $props();
  let plan = $state(null);
  let busy = $state(false);
  let applying = $state(false);
  let error = $state('');
  let enabled = $state({
    newPhotos: true,
    metadata: true,
    collections: true,
    develop: true,
    exif: true,
  });
  let useLrcat = $state([]);
  let useCategories = $state([]);
  let removedOpen = $state(false);
  let token = 0;

  const categories = [
    ['newPhotos', 'new_photos', 'catalog.lrSyncNewPhotos', 'newPhotos'],
    ['metadata', 'metadata', 'catalog.lrSyncMetadata', 'metadataChanges'],
    ['collections', 'collections', 'catalog.lrSyncCollections', 'collectionChanges'],
    ['develop', 'develop', 'catalog.lrSyncDevelop', 'developChanges'],
    ['exif', 'exif', 'catalog.lrSyncExif', 'exifChanges'],
  ];

  $effect(() => {
    if (!open || !source?.id) return;
    const current = ++token;
    plan = null;
    error = '';
    enabled = { newPhotos: true, metadata: true, collections: true, develop: true };
    useLrcat = [];
    useCategories = [];
    removedOpen = false;
    busy = true;
    libraryPrepareLrcatSync(source.id)
      .then((value) => {
        if (current === token) plan = value;
      })
      .catch((failure) => {
        if (current === token) error = catalogImportError(failure);
      })
      .finally(() => {
        if (current === token) busy = false;
      });
  });

  function countFor(key) {
    return Number(plan?.counts?.[key] || 0);
  }

  function toggle(values, value, checked) {
    return checked ? [...values, value] : values.filter((item) => item !== value);
  }

  async function apply() {
    if (!plan) return;
    busy = true;
    applying = true;
    error = '';
    try {
      const result = await libraryApplyLrcatSync(plan.runId, {
        ...enabled,
        useLightroomConflicts: useLrcat,
        useLightroomCategories: useCategories,
      });
      onapplied?.(result);
      onclose?.();
    } catch (failure) {
      error = catalogImportError(failure);
    } finally {
      busy = false;
      applying = false;
    }
  }

  // The backend unwinds a cancelled apply and records it in recent operations.
  function cancel() {
    if (applying && plan) void libraryCancelLrcatSync(plan.runId).catch(() => {});
    onclose?.();
  }

  async function undo() {
    busy = true;
    error = '';
    try {
      const result = await libraryUndoLastLrcatSync(source.id);
      onapplied?.(result);
      onclose?.();
    } catch (failure) {
      error = catalogImportError(failure);
    } finally {
      busy = false;
    }
  }
</script>

<ModalShell
  {open}
  overlayClass="lr-sync-overlay"
  dialogClass="lr-sync-dialog"
  labelledby="lr-sync-title"
  onclose={cancel}
  closeOnBackdrop={false}
>
  <header>
    <div>
      <p>{t('catalog.lrSyncKicker')}</p>
      <h2 id="lr-sync-title">{source?.label || t('catalog.lrSyncAction')}</h2>
    </div>
    <CloseButton label={t('common.close')} onclick={cancel} />
  </header>

  {#if busy && !plan}
    <p class="status">{t('catalog.lrSyncScanning')}</p>
  {:else if plan}
    <div class="categories">
      {#each categories as [key, wire, label, countKey] (key)}
        <div class="category">
          <label>
            <input type="checkbox" bind:checked={enabled[key]} />
            <span>{t(label)}</span><b>{countFor(countKey)}</b>
          </label>
          {#if plan.conflicts.some((item) => item.category === wire)}
            <label class="category-resolution">
              <input
                type="checkbox"
                checked={useCategories.includes(wire)}
                onchange={(event) =>
                  (useCategories = toggle(
                    useCategories,
                    wire,
                    event.currentTarget.checked,
                  ))}
              />
              <span>{t('catalog.lrSyncUseCategory')}</span>
            </label>
          {/if}
        </div>
      {/each}
    </div>

    {#if plan.counts.removedPhotos > 0}
      <div class="removed-disclosure" class:is-open={removedOpen}>
        <button
          type="button"
          class="removed-summary"
          aria-expanded={removedOpen}
          onclick={() => (removedOpen = !removedOpen)}
        >
          <span>{t('catalog.lrSyncRemoved', { count: plan.counts.removedPhotos })}</span>
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m6 4 4 4-4 4" /></svg>
        </button>
        <div class="removed-reveal" class:is-open={removedOpen}>
          <div class="removed-clip" inert={!removedOpen}>
            <ul>
              {#each plan.removedPaths as path (path)}<li>{path}</li>{/each}
            </ul>
          </div>
        </div>
      </div>
    {/if}

    {#if plan.conflicts.length}
      <section>
        <h3>{t('catalog.lrSyncConflicts', { count: plan.conflicts.length })}</h3>
        <div class="conflicts">
          {#each plan.conflicts as conflict (conflict.id)}
            <label>
              <input
                type="checkbox"
                checked={useLrcat.includes(conflict.id)}
                onchange={(event) =>
                  (useLrcat = toggle(
                    useLrcat,
                    conflict.id,
                    event.currentTarget.checked,
                  ))}
              />
              <span>{basename(conflict.path) || t('catalog.lrSyncCollection')}</span>
              <b>{t(`catalog.lrSyncCategory_${conflict.category}`)}</b>
            </label>
          {/each}
        </div>
      </section>
    {/if}
  {/if}

  {#if error}<p class="error">{error}</p>{/if}
  <footer>
    <Button variant="ghost" disabled={busy} onclick={undo}>{t('catalog.lrSyncUndo')}</Button>
    <span></span>
    <Button variant="ghost" onclick={cancel}>{t('common.cancel')}</Button>
    <Button disabled={busy || !plan} onclick={apply}
      >{busy ? t('catalog.lrSyncApplying') : t('catalog.lrSyncApply')}</Button
    >
  </footer>
</ModalShell>

<style>
  :global(.lr-sync-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.lr-sync-dialog) {
    display: flex;
    flex-direction: column;
    gap: var(--space-md);
    width: min(48rem, 94vw);
    max-height: 88vh;
    overflow: auto;
    padding: var(--space-lg);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--brut-shadow);
  }

  header,
  footer,
  .category label,
  .conflicts label {
    display: flex;
    align-items: center;
  }

  header,
  footer {
    justify-content: space-between;
    gap: var(--space-sm);
  }

  header p,
  h2,
  h3,
  .status,
  .error {
    margin: 0;
  }

  header p,
  h3 {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .categories {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: var(--space-xs);
  }

  .category {
    padding: var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }

  .category label,
  .conflicts label {
    gap: var(--space-2xs);
  }

  .category label span,
  .conflicts label span {
    flex: 1;
  }

  .category label b,
  .conflicts label b {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1 var(--mono);
  }

  .category-resolution {
    margin-top: var(--space-2xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .removed-disclosure,
  section {
    padding: var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .removed-summary {
    display: flex;
    width: 100%;
    align-items: center;
    justify-content: space-between;
    padding: 0;
    cursor: pointer;
    color: var(--text-muted);
    text-align: left;
    background: transparent;
    border: 0;
    font-size: var(--fs-xs);
  }

  .removed-summary:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  .removed-summary svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
    transition: transform var(--dur-base) var(--ease-out);
  }

  .removed-disclosure.is-open .removed-summary svg {
    transform: rotate(90deg);
  }

  .removed-reveal {
    display: grid;
    grid-template-rows: 0fr;
    opacity: 0;
    transform: translateX(var(--space-2xs));
    transition:
      grid-template-rows var(--dur-base) var(--ease-out),
      opacity var(--dur-fast) var(--ease-out),
      transform var(--dur-base) var(--ease-out);
  }

  .removed-reveal.is-open {
    grid-template-rows: 1fr;
    opacity: 1;
    transform: translateX(0);
  }

  .removed-clip {
    min-height: 0;
    overflow: hidden;
  }

  ul {
    max-height: 10rem;
    overflow: auto;
    margin-bottom: 0;
    padding-left: var(--space-lg);
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.5 var(--mono);
  }

  .conflicts {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    max-height: 15rem;
    overflow: auto;
    margin-top: var(--space-xs);
  }

  .status {
    color: var(--text-muted);
  }

  .error {
    color: var(--error);
    font-size: var(--fs-xs);
  }

  footer {
    padding-top: var(--space-sm);
    border-top: 1px solid var(--border);
  }

  footer span {
    flex: 1;
  }

  @media (max-width: 40rem) {
    .categories {
      grid-template-columns: 1fr;
    }
  }
</style>
