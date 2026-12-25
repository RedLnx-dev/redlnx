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
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import TabStrip from '../TabStrip.svelte';
  import { showToast, t } from '../lib/library-bridge.js';
  import {
    deletePrintJob,
    deletePrintLayout,
    renamePrintJob,
    renamePrintLayout,
    savePrintJob,
    savePrintLayout,
  } from '../lib/print-sheet.svelte.js';
  import {
    applySavedLayout,
    chooseLayout,
    desk,
    openSavedJob,
  } from '../lib/print/desk.svelte.js';
  import {
    LAYOUT_IDS,
    normalizeSettings,
    pageSize,
    planSheets,
    withLayout,
  } from '../lib/print/sheet.js';

  let {
    savedLayouts = $bindable([]),
    savedJobs = $bindable([]),
  } = $props();

  let tab = $state('layouts');
  let savingName = $state('');
  let savingKind = $state(null);
  let editingId = $state(null);
  let editingName = $state('');

  // Sample photo slots so miniature SVG previews draw realistic cell blocks.
  const SAMPLE_ITEMS = Array.from({ length: 40 }, (_, i) => ({
    key: `sample-${i}`,
    asset: { width: 3, height: 2 },
    on: true,
    fill: null,
    crop: { zoom: 1, x: 0.5, y: 0.5 },
  }));

  function previewOf(settings) {
    const page = pageSize(settings);
    const plan = planSheets(settings, SAMPLE_ITEMS, 1);
    const cells = plan.cellsOf(0).map((cell) => cell.box);
    return {
      width: page.width,
      height: page.height,
      cells,
      hasMat: settings.frame?.mat?.on,
      hasBorder: settings.frame?.border?.on || settings.frame?.outline?.on,
      hasCaption: Object.values(settings.caption || {}).some((v) => v === true),
    };
  }

  const builtInCards = $derived.by(() => {
    const base = desk.settings ?? normalizeSettings({});
    return LAYOUT_IDS.map((id) => ({
      id,
      label: t(`print.layouts.${id}`),
      preview: previewOf(withLayout(base, id)),
    }));
  });

  function beginSave(kind) {
    savingKind = kind;
    savingName = kind === 'job' && desk.job?.name ? desk.job.name : '';
  }

  async function commitSave() {
    const name = savingName.trim();
    if (!name || !desk.settings) return;
    try {
      if (savingKind === 'layout') {
        savedLayouts = await savePrintLayout({
          id: '',
          name,
          settings: $state.snapshot(desk.settings),
        });
        showToast(t('print.layoutSaved', { name }), 'success');
      } else if (savingKind === 'job') {
        const snapshot = $state.snapshot(desk.doc);
        const existingId = desk.job?.name === name ? desk.job.id : '';
        savedJobs = await savePrintJob({
          id: existingId,
          name,
          updatedAt: '',
          doc: snapshot,
        });
        const match = savedJobs.find((item) => item.name === name);
        if (match) desk.job = { id: match.id, name: match.name };
        showToast(t('print.jobSaved', { name }), 'success');
      }
      savingKind = null;
      savingName = '';
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  function startRename(item) {
    editingId = item.id;
    editingName = item.name;
  }

  async function commitRename(kind, id) {
    const name = editingName.trim();
    editingId = null;
    if (!name) return;
    try {
      if (kind === 'layout') {
        savedLayouts = await renamePrintLayout(id, name);
      } else {
        savedJobs = await renamePrintJob(id, name);
        if (desk.job?.id === id) desk.job = { id, name };
      }
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  async function removeItem(kind, item) {
    const saved = $state.snapshot(item);
    try {
      if (kind === 'layout') {
        savedLayouts = await deletePrintLayout(saved.id);
      } else {
        savedJobs = await deletePrintJob(saved.id);
        if (desk.job?.id === saved.id) desk.job = null;
      }
      const dismiss = showToast(t('print.deleted', { name: saved.name }), 'info', {
        action: t('shortcuts.actions.undo'),
        onaction: async () => {
          dismiss();
          try {
            if (kind === 'layout') savedLayouts = await savePrintLayout(saved);
            else savedJobs = await savePrintJob(saved);
          } catch (error) {
            showToast(String(error), 'error');
          }
        },
      });
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  function formatJobDate(iso) {
    if (!iso) return '';
    try {
      return new Date(iso).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
    } catch (_) {
      return '';
    }
  }
</script>

{#snippet miniPage(preview)}
  <svg
    class="mini-svg"
    viewBox={`0 0 ${preview.width} ${preview.height}`}
    aria-hidden="true"
  >
    <rect class="mini-paper" x="0" y="0" width={preview.width} height={preview.height} />
    {#each preview.cells.slice(0, 36) as cell, idx (idx)}
      {#if preview.hasMat}
        <rect
          class="mini-mat"
          x={cell.x}
          y={cell.y}
          width={cell.width}
          height={cell.height}
        />
      {/if}
      <rect
        class="mini-cell"
        x={cell.x + (preview.hasMat ? cell.width * 0.14 : 0)}
        y={cell.y + (preview.hasMat ? cell.height * 0.14 : 0)}
        width={cell.width * (preview.hasMat ? 0.72 : 1)}
        height={cell.height * (preview.hasMat ? 0.68 : 1)}
      />
      {#if preview.hasCaption}
        <rect
          class="mini-caption"
          x={cell.x + cell.width * 0.18}
          y={cell.y + cell.height + 1.5}
          width={cell.width * 0.64}
          height={Math.max(1.2, preview.height * 0.008)}
        />
      {/if}
    {/each}
  </svg>
{/snippet}

<aside class="rail" aria-label={t('print.layoutsHeading')}>
  <div class="rail-tabs">
    <TabStrip
      tabs={[
        { key: 'layouts', label: t('print.layoutsTab') },
        { key: 'jobs', label: t('print.jobsTab') },
      ]}
      active={tab}
      onselect={(value) => {
        tab = value;
        savingKind = null;
        editingId = null;
      }}
    />
  </div>

  <div class="rail-scroll">
    {#if tab === 'layouts'}
      <section class="section">
        <div class="section-head">
          <span>{t('print.builtInLayouts')}</span>
        </div>
        <div class="grid">
          {#each builtInCards as card (card.id)}
            {@const active = desk.settings?.layout === card.id}
            <button
              type="button"
              class="card"
              class:active
              aria-pressed={active}
              onclick={() => chooseLayout(card.id)}
            >
              <span class="thumb">{@render miniPage(card.preview)}</span>
              <span class="label" dir="auto">{card.label}</span>
            </button>
          {/each}
        </div>
      </section>

      <section class="section">
        <div class="section-head">
          <span>{t('print.savedLayouts')}</span>
          <button
            type="button"
            class="head-action"
            title={t('print.saveLayout')}
            aria-label={t('print.saveLayout')}
            onclick={() => beginSave('layout')}
          >
            <MenuIcon name="add" size={14} />
          </button>
        </div>

        {#if savingKind === 'layout'}
          <form class="inline-form" onsubmit={(event) => { event.preventDefault(); void commitSave(); }}>
            <input
              class="form-input"
              type="text"
              maxlength="80"
              placeholder={t('print.layoutNamePlaceholder')}
              bind:value={savingName}
            />
            <div class="inline-actions">
              <Button size="sm" variant="primary" type="submit" disabled={!savingName.trim()}>{t('common.save')}</Button>
              <Button size="sm" variant="ghost" type="button" onclick={() => (savingKind = null)}>{t('common.cancel')}</Button>
            </div>
          </form>
        {/if}

        {#if savedLayouts.length}
          <ul class="saved-list">
            {#each savedLayouts as item (item.id)}
              {@const active = desk.settings?.layout === `saved:${item.id}`}
              {@const preview = previewOf(normalizeSettings(item.settings))}
              <li class="saved-row" class:active>
                {#if editingId === item.id}
                  <form class="rename-form" onsubmit={(event) => { event.preventDefault(); void commitRename('layout', item.id); }}>
                    <input class="form-input" type="text" maxlength="80" bind:value={editingName} />
                    <button type="submit" class="row-icon" aria-label={t('common.save')}><MenuIcon name="check" size={13} /></button>
                  </form>
                {:else}
                  <button type="button" class="saved-main" onclick={() => applySavedLayout(item)}>
                    <span class="saved-mini">{@render miniPage(preview)}</span>
                    <span class="saved-name">{item.name}</span>
                  </button>
                  <div class="row-actions">
                    <button type="button" class="row-icon" aria-label={t('print.rename')} title={t('print.rename')} onclick={() => startRename(item)}>
                      <MenuIcon name="rename" size={13} />
                    </button>
                    <button type="button" class="row-icon danger" aria-label={t('print.delete')} title={t('print.delete')} onclick={() => void removeItem('layout', item)}>
                      <MenuIcon name="remove" size={13} />
                    </button>
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        {:else if savingKind !== 'layout'}
          <p class="empty-hint">{t('print.noSavedLayouts')}</p>
        {/if}
      </section>
    {:else}
      <section class="section">
        {#if savingKind !== 'job'}
          <Button size="sm" variant="secondary" block onclick={() => beginSave('job')}>
            <MenuIcon name="add" size={13} />
            {t('print.saveJob')}
          </Button>
        {:else}
          <form class="inline-form" onsubmit={(event) => { event.preventDefault(); void commitSave(); }}>
            <input
              class="form-input"
              type="text"
              maxlength="80"
              placeholder={t('print.jobNamePlaceholder')}
              bind:value={savingName}
            />
            <div class="inline-actions">
              <Button size="sm" variant="primary" type="submit" disabled={!savingName.trim()}>{t('common.save')}</Button>
              <Button size="sm" variant="ghost" type="button" onclick={() => (savingKind = null)}>{t('common.cancel')}</Button>
            </div>
          </form>
        {/if}

        {#if savedJobs.length}
          <ul class="saved-list">
            {#each savedJobs as item (item.id)}
              {@const active = desk.job?.id === item.id}
              {@const count = Array.isArray(item.doc?.items) ? item.doc.items.length : 0}
              <li class="saved-row" class:active>
                {#if editingId === item.id}
                  <form class="rename-form" onsubmit={(event) => { event.preventDefault(); void commitRename('job', item.id); }}>
                    <input class="form-input" type="text" maxlength="80" bind:value={editingName} />
                    <button type="submit" class="row-icon" aria-label={t('common.save')}><MenuIcon name="check" size={13} /></button>
                  </form>
                {:else}
                  <button type="button" class="saved-main job-main" onclick={() => openSavedJob(item)}>
                    <span class="saved-name">{item.name}</span>
                    <small class="saved-meta">
                      {[t('catalog.photoCount', { count }), formatJobDate(item.updatedAt)].filter(Boolean).join(', ')}
                    </small>
                  </button>
                  <div class="row-actions">
                    <button type="button" class="row-icon" aria-label={t('print.rename')} title={t('print.rename')} onclick={() => startRename(item)}>
                      <MenuIcon name="rename" size={13} />
                    </button>
                    <button type="button" class="row-icon danger" aria-label={t('print.delete')} title={t('print.delete')} onclick={() => void removeItem('job', item)}>
                      <MenuIcon name="remove" size={13} />
                    </button>
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        {:else if savingKind !== 'job'}
          <p class="empty-hint">{t('print.noSavedJobs')}</p>
        {/if}
      </section>
    {/if}
  </div>
</aside>

<style>
  .rail {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    min-height: 0;
    border-inline-end: 1px solid var(--border);
    background: var(--bg-subtle);
  }
  .rail-tabs {
    padding: var(--space-sm);
    border-bottom: 1px solid var(--border);
  }
  .rail-tabs :global(.me-tabstrip-tab) {
    padding-block: var(--space-xs);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .rail-scroll {
    display: flex;
    flex-direction: column;
    gap: var(--space-md);
    min-height: 0;
    padding: var(--space-sm);
    overflow-y: auto;
  }
  .section {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
  }
  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1.2 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .head-action {
    display: grid;
    place-items: center;
    width: var(--hit-min);
    height: var(--hit-min);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }
  .head-action:hover {
    border-color: var(--border-light);
    background: var(--surface-hover);
    color: var(--text-bright);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-xs);
  }
  .card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    color: var(--text);
    cursor: pointer;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }
  .card:hover {
    border-color: var(--border-light);
    background: var(--surface-hover);
  }
  .card.active {
    border-color: var(--primary);
    background: var(--primary-bg);
    color: var(--text-bright);
  }
  .thumb {
    display: grid;
    place-items: center;
    width: 100%;
    height: calc(var(--space-xl) * 2.1);
  }
  .mini-svg {
    display: block;
    max-width: 100%;
    max-height: 100%;
    border: 1px solid var(--border-light);
  }
  .mini-paper {
    fill: var(--viewer-bg-white);
  }
  .mini-mat {
    fill: var(--viewer-bg-pearl);
  }
  .mini-cell {
    fill: var(--viewer-bg-graphite);
  }
  .card.active .mini-cell {
    fill: var(--primary);
  }
  .mini-caption {
    fill: var(--viewer-bg-neutral);
  }
  .label {
    max-width: 100%;
    overflow: hidden;
    font: 600 var(--fs-3xs) / 1.2 var(--mono);
    text-align: center;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .inline-form {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    padding: var(--space-xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }
  .inline-form .form-input,
  .rename-form .form-input {
    min-height: var(--hit-min);
    padding: var(--space-3xs) var(--space-xs);
    font-size: var(--fs-xs);
  }
  .inline-actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2xs);
  }
  .saved-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .saved-row {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }
  .saved-row.active {
    border-color: var(--primary);
    background: var(--primary-bg);
  }
  .saved-main {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-xs);
    min-width: 0;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text);
    text-align: start;
    cursor: pointer;
  }
  .job-main {
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-3xs);
  }
  .saved-mini {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
  }
  .saved-name {
    max-width: 100%;
    overflow: hidden;
    color: var(--text-bright);
    font: 600 var(--fs-xs) / 1.2 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .saved-meta {
    color: var(--text-muted);
    font: 500 var(--fs-3xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .row-actions {
    display: flex;
    flex: none;
    gap: var(--space-3xs);
  }
  .row-icon {
    display: grid;
    place-items: center;
    width: var(--hit-min);
    height: var(--hit-min);
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }
  .row-icon:hover {
    background: var(--surface-hover);
    color: var(--text-bright);
  }
  .row-icon.danger:hover {
    color: var(--error);
  }
  .rename-form {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-2xs);
  }
  .empty-hint {
    margin: 0;
    padding: var(--space-xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
</style>
