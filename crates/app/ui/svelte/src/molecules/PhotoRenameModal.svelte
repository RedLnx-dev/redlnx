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
  import { untrack } from 'svelte';
  import { basename } from '../../shared/path.js';
  import { openContextMenu } from '../lib/context-menu.svelte.js';
  import AlertMark from '../atoms/AlertMark.svelte';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import ModalShell from './ModalShell.svelte';
  import NameTemplateField from './NameTemplateField.svelte';
  import { PHOTO_NAME_TOKENS, stemOf, templateParts } from '../lib/export-filename.js';
  import { loadIptcFields } from '../lib/iptc.svelte.js';
  import { libraryAssetDetails, t } from '../lib/library-bridge.js';
  import { assetThumbnailUrl, requestAssetThumbnails } from '../lib/library/asset-thumbs.svelte.js';
  import {
    RENAME_ORDERS,
    deleteNameTemplate,
    lastRename,
    loadRenameScope,
    nameTemplates,
    photoRename,
    photosToRename,
    rememberRename,
    renamePlan,
    renameRows,
    saveNameTemplate,
  } from '../lib/photo-rename.svelte.js';
  import { RowWindow } from '../lib/row-window.svelte.js';

  // Renames the photos on disk, sidecars and pair partners with them. The list
  // is what will be written: every clash and every forbidden character shows
  // in it before the files change.
  const DETAILS_AT_ONCE = 8;

  let template = $state('');
  let order = $state('capture');
  let taken = $state('number');
  let scope = $state.raw(null);
  let scopeError = $state('');
  let facts = $state.raw({});
  let savingAs = $state(null);
  let onlyIssues = $state(false);
  // One photo is given a name by hand; a template takes a click more.
  let byHand = $state(false);
  let busy = $state(false);
  let rowHeight = $state(0);
  const list = new RowWindow();

  const assets = $derived(photoRename.assets);
  const photos = $derived(assets ? photosToRename(assets, scope, order) : []);
  const tokens = $derived(new Set(templateParts(template).map((part) => part.token)));
  const camera = $derived(tokens.has('camera'));
  const title = $derived(tokens.has('title'));
  const loading = $derived(!scope || photos.some(({ asset_id: id }) =>
    (camera && facts[id]?.camera === undefined) || (title && facts[id]?.title === undefined)));
  const rows = $derived(loading ? [] : renamePlan(photos, { template, scope, taken: byHand ? 'stop' : taken, facts }));
  const wrong = (row) => row.state === 'error' || row.state === 'blocked';
  const noted = (row) => row.issue || row.suffix || row.replaced.length || row.reserved || row.missing.length;
  const count = $derived({
    rename: rows.filter((row) => row.state === 'rename').length,
    error: rows.filter(wrong).length,
    noted: rows.filter(noted).length,
    kept: rows.filter((row) => row.state === 'same' || row.state === 'blocked').length,
  });
  const listed = $derived(onlyIssues ? rows.filter(noted) : rows);
  const span = $derived(list.range(listed.length, rowHeight || 1));
  const shown = $derived(listed.slice(...span).map((row, index) => ({ row, at: span[0] + index })));
  const ready = $derived(!loading && !busy && count.rename > 0 && count.error === 0);
  const only = $derived(byHand ? rows[0] : null);
  const clashes = $derived(rows.some((row) => row.suffix || row.issue === 'taken'));
  const current = $derived(nameTemplates.list.find((entry) => entry.template === template)?.name ?? '');

  $effect(() => {
    const opened = photoRename.assets;
    if (!opened) return;
    ({ template, order, taken } = untrack(lastRename));
    byHand = opened.length === 1;
    if (byHand) template = stemOf(basename(opened[0].path));
    scope = null;
    scopeError = '';
    facts = {};
    savingAs = null;
    onlyIssues = false;
    let live = true;
    loadRenameScope(opened.map((asset) => String(asset.asset_id)))
      .then((found) => live && (scope = found))
      .catch((error) => live && (scopeError = String(error)));
    return () => (live = false);
  });

  // Camera and title are read only for a name that uses them.
  $effect(() => {
    const wanted = photoRename.assets;
    if (!wanted || !camera) return;
    let live = true;
    void readCameras(wanted, () => live);
    return () => (live = false);
  });
  $effect(() => {
    const wanted = photoRename.assets;
    if (!wanted || !title) return;
    let live = true;
    void loadIptcFields(wanted.map((asset) => asset.path), {
      isCurrent: () => live,
      onread: (read) => {
        const titles = new Map(read.map(({ path, fields }) => [path, fields?.title ?? '']));
        addFacts(wanted.filter((asset) => titles.has(asset.path)).map((asset) => [asset, { title: titles.get(asset.path) }]));
      },
    });
    return () => (live = false);
  });

  function addFacts(found) {
    const next = { ...facts };
    for (const [asset, fact] of found) next[asset.asset_id] = { ...next[asset.asset_id], ...fact };
    facts = next;
  }

  async function readCameras(wanted, isCurrent) {
    const left = wanted.filter((asset) => untrack(() => facts)[asset.asset_id]?.camera === undefined);
    for (let at = 0; at < left.length && isCurrent(); at += DETAILS_AT_ONCE) {
      const part = left.slice(at, at + DETAILS_AT_ONCE);
      const details = await Promise.all(part.map((asset) => libraryAssetDetails(asset.asset_id).catch(() => null)));
      if (isCurrent()) addFacts(part.map((asset, index) => [asset, { camera: details[index]?.model ?? '' }]));
    }
  }

  $effect(() => {
    if (assets) void requestAssetThumbnails(byHand ? photos : shown.map(({ row }) => row.photo));
  });

  function measureRow(node) {
    // The window grows with the rows: measured outside the pass that saw them
    // change, or each would call the other.
    let frame = 0;
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => (rowHeight = node.offsetHeight));
    });
    observer.observe(node);
    return {
      destroy() {
        cancelAnimationFrame(frame);
        observer.disconnect();
      },
    };
  }

  function close() {
    if (!busy) photoRename.assets = null;
  }

  function keepTemplate(event) {
    event.preventDefault();
    const name = savingAs?.trim();
    if (!name) return;
    saveNameTemplate(name, template);
    savingAs = null;
  }

  async function apply() {
    if (!ready) return;
    busy = true;
    if (!byHand) rememberRename({ template, order, taken });
    const renamed = await renameRows(rows);
    busy = false;
    if (renamed) photoRename.assets = null;
  }

  function openTemplates(event) {
    openContextMenu(event, [
      nameTemplates.list.map((entry) => ({
        id: entry.name,
        label: entry.name,
        selected: entry.name === current,
        onselect: () => (template = entry.template),
      })),
      [
        !current && template.trim() && { id: 'save', icon: 'add', label: t('rename.save'), onselect: () => (savingAs = '') },
        current && { id: 'delete', icon: 'remove', label: t('rename.delete', { name: current }), onselect: () => deleteNameTemplate(current) },
      ],
    ]);
  }

  function useTemplate() {
    ({ template } = lastRename());
    byHand = false;
  }

  // The dialog's entry point, which it focuses and selects.
  const entry = (node) => node.setAttribute('autofocus', '');

  function issueText(row) {
    if (row.issue) return t(`rename.issue.${row.issue}`);
    const notes = [];
    if (row.suffix) notes.push(t('rename.issue.numbered'));
    if (row.replaced.length) notes.push(t('rename.issue.replaced', { characters: row.replaced.join(' ') }));
    if (row.reserved) notes.push(t('rename.issue.reserved', { name: row.reserved }));
    if (row.missing.length) {
      notes.push(t('rename.issue.missing', { names: row.missing.map((token) => t(`nameTokens.${token}`)).join(', ') }));
    }
    return notes.join('. ');
  }
</script>

<ModalShell
  open={Boolean(assets)}
  usePortal
  overlayClass="rename-overlay"
  dialogClass={byHand ? 'rename-modal by-hand' : 'rename-modal'}
  labelledby="rename-title"
  closeOnBackdrop={!busy}
  closeOnEscape={!busy}
  onclose={close}
>
  <header>
    <h2 id="rename-title">{t(byHand ? 'rename.one' : 'catalog.renamePhotos')}</h2>
    {#if !byHand}<p>{t('catalog.photoCount', { count: photos.length })}</p>{/if}
    <CloseButton label={t('common.close')} disabled={busy} onclick={close} />
  </header>

  {#if byHand}
    {@const src = photos[0] && assetThumbnailUrl(photos[0])}
    <form
      class="single"
      inert={busy}
      onsubmit={(event) => {
        event.preventDefault();
        void apply();
      }}
    >
      <i class="thumb">{#if src}<img {src} alt="" draggable="false" />{/if}</i>
      <div class="hand">
        <label class="typed">
          <input use:entry class="form-input" aria-label={t('rename.next')} dir="auto" spellcheck="false" autocomplete="off" bind:value={template} />
          <span>{only?.ending ?? ''}</span>
        </label>
        <small class:bad={only && wrong(only)}>
          {only ? issueText(only) : ''}{#if only?.photo.partner && !issueText(only)}+ {only.photo.partner.path.split('.').pop().toUpperCase()}{/if}
        </small>
      </div>
    </form>
  {:else}
    <section class="builder" inert={busy}>
      <NameTemplateField tr={t} bind:template tokens={PHOTO_NAME_TOKENS} sample={photos[0]?.capture_ts} label={t('rename.newName')} />
      {#if savingAs !== null}
        <form class="saving" onsubmit={keepTemplate}>
          <!-- svelte-ignore a11y_autofocus -->
          <input class="form-input" bind:value={savingAs} placeholder={t('rename.saveName')} aria-label={t('rename.saveName')} autofocus
            onkeydown={(event) => {
              if (event.key !== 'Escape') return;
              event.preventDefault();
              savingAs = null;
            }} />
          <Button size="sm" type="submit" disabled={!savingAs.trim()}>{t('rename.save')}</Button>
        </form>
      {/if}
      <div class="how">
        {#if tokens.has('n') && photos.length > 1}
          <label>
            {t('rename.order')}
            <select class="kit-select" bind:value={order}>
              {#each RENAME_ORDERS as value (value)}<option {value}>{t(`rename.orders.${value}`)}</option>{/each}
            </select>
          </label>
        {/if}
        {#if clashes}
          <label>
            {t('rename.taken')}
            <select class="kit-select" bind:value={taken}>
              {#each ['number', 'stop'] as value (value)}<option {value}>{t(`rename.takens.${value}`)}</option>{/each}
            </select>
          </label>
        {/if}
        <span class="templates">
          <Button size="sm" variant="ghost" onclick={openTemplates}><MenuIcon name="batch" size={14} />{t('iptc.templates')}</Button>
        </span>
      </div>
    </section>

    <section class="list" aria-busy={loading || busy}>
      <div class="rows" use:list.attach>
        <div class="space" style:height={`${Math.max(1, listed.length) * rowHeight}px`}>
          {#if photos.length}<div class="row probe" use:measureRow aria-hidden="true"><i class="thumb"></i></div>{/if}
          {#if loading && !scopeError}<p class="loading">{t('common.loading')}</p>{/if}
          {#each shown as { row, at } (row.photo.asset_id)}
            {@const src = assetThumbnailUrl(row.photo)}
            {@const note = issueText(row)}
            <div class="row {row.state}" style:transform={`translateY(${at * rowHeight}px)`}>
              <i class="thumb">{#if src}<img {src} alt="" draggable="false" />{/if}</i>
              <span class="was" dir="auto" title={row.current}>{row.current}</span>
              <span class="arrow" aria-hidden="true">{#if row.state === 'rename'}<MenuIcon name="chevron-right" size={13} />{/if}</span>
              <span class="will">
                <span class="name" dir="auto" title={row.next}>
                  {#if row.state === 'same' || row.state === 'blocked'}{row.current}{:else}{row.stem}{#if row.suffix}<mark>{row.suffix}</mark>{/if}{row.ending}{/if}
                </span>
                {#if note}
                  <small class:bad={wrong(row)} title={note}>
                    {#if wrong(row)}<AlertMark size={11} />{/if}<span>{note}</span>
                  </small>
                {/if}
              </span>
              {#if row.photo.partner}
                <span class="pair">+ {row.photo.partner.path.split('.').pop().toUpperCase()}</span>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    </section>
  {/if}

  <footer>
    {#if scopeError}<span class="footer-error" title={scopeError}>{scopeError}</span>
    {:else if byHand}<Button size="sm" variant="ghost" disabled={busy} onclick={useTemplate}>{t('rename.useTemplate')}</Button>
    {:else if count.noted || onlyIssues}
      <Button variant="ghost" size="sm" selected={onlyIssues} onclick={() => (onlyIssues = !onlyIssues)}>
        <MenuIcon name="filter" size={13} />{t(count.error ? 'rename.toFix' : 'rename.toCheck', { count: count.error || count.noted })}
      </Button>
    {:else if count.kept}<span class="kept">{t('rename.kept', { count: count.kept })}</span>{/if}
    <div class="actions">
      <Button variant="ghost" disabled={busy} onclick={close}>{t('common.cancel')}</Button>
      <Button variant="primary" disabled={!ready} onclick={apply}>
        {busy ? t('rename.running') : byHand ? t('rename.runOne') : t('rename.run', { count: count.rename })}
      </Button>
    </div>
  </footer>
</ModalShell>

<style>
  :global(.rename-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    padding: var(--space-md);
    place-items: center;
    background: var(--modal-scrim);
  }
  /* As tall as its photos, up to the window. */
  :global(.rename-modal) {
    display: flex;
    flex-direction: column;
    width: min(calc(var(--space-xl) * 26), calc(100vw - var(--space-xl)));
    max-height: min(calc(var(--space-xl) * 26), calc(100vh - var(--space-xl)));
    overflow: hidden;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
    color: var(--text-muted);
    font: 500 var(--fs-xs) / 1.3 var(--mono);
  }
  :global(.rename-modal.by-hand) {
    width: min(calc(var(--space-xl) * 16), calc(100vw - var(--space-xl)));
  }
  header,
  footer,
  .how,
  .how label,
  .saving,
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
  }
  header,
  footer {
    flex: none;
    padding: var(--space-sm) var(--space-md);
  }
  header {
    border-bottom: 1px solid var(--border);
  }
  footer {
    border-top: 1px solid var(--border);
  }
  h2 {
    margin: 0;
    color: var(--text-bright);
    font: 700 var(--fs-lg) / 1.2 var(--mono);
  }
  header p {
    margin: 0;
  }
  header > :global(:last-child),
  .actions,
  .templates {
    margin-inline-start: auto;
  }
  .single {
    display: grid;
    grid-template-columns: calc(var(--space-xl) * 3) minmax(0, 1fr);
    align-items: center;
    gap: var(--space-md);
    padding: var(--space-md);
  }
  .single .thumb {
    height: calc(var(--space-xl) * 2.4);
  }
  .hand {
    display: grid;
    gap: var(--space-2xs);
  }
  .typed {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-xs);
    font-size: var(--fs-sm);
  }
  .hand small {
    min-height: 1.3em;
    font-size: var(--fs-2xs);
  }
  .builder {
    display: grid;
    flex: none;
    gap: var(--space-sm);
    padding: var(--space-md);
    border-bottom: 1px solid var(--border);
  }
  .how {
    flex-wrap: wrap;
    gap: var(--space-xs) var(--space-md);
  }
  .how .kit-select,
  .saving .form-input {
    padding-block: var(--space-2xs);
    font-size: var(--fs-xs);
  }
  .list {
    display: flex;
    flex: 0 1 auto;
    flex-direction: column;
    min-height: 0;
  }
  .rows {
    min-height: 0;
    overflow-y: auto;
    background: var(--bg);
  }
  .space {
    position: relative;
  }
  .row {
    position: absolute;
    inset-block-start: 0;
    inset-inline: 0;
    display: grid;
    grid-template-columns: calc(var(--space-xl) * 1.6) minmax(0, 2fr) var(--space-md) minmax(0, 3fr) calc(var(--space-xl) * 1.5);
    align-items: center;
    gap: var(--space-xs);
    padding: var(--space-3xs) var(--space-md);
    border-bottom: 1px solid var(--border);
  }
  .row:not(.probe):hover {
    background: var(--surface-hover);
  }
  .probe {
    visibility: hidden;
  }
  .thumb {
    display: block;
    height: calc(var(--space-xl) * 1.05);
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: var(--media-bg);
  }
  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .was,
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .arrow {
    display: grid;
    place-items: center;
  }
  .arrow:dir(rtl) {
    transform: scaleX(-1);
  }
  .will {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .name {
    color: var(--text-bright);
    font-weight: 700;
  }
  .same .name,
  .blocked .name {
    color: var(--text-muted);
    font-weight: 500;
  }
  mark {
    padding: 0;
    background: transparent;
    color: var(--warning);
  }
  .will small {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
    overflow: hidden;
    color: var(--warning);
    font: 500 var(--fs-2xs) / 1.2 var(--mono);
    white-space: nowrap;
  }
  .will small span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .same .will small {
    color: var(--text-muted);
  }
  .error .name,
  small.bad,
  .will small.bad,
  .footer-error {
    color: var(--error);
  }
  .pair {
    justify-self: end;
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font: 600 var(--fs-2xs) / 1 var(--mono);
  }
  .loading {
    padding: var(--space-md);
  }
  .footer-error {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
