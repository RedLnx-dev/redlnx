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
  import Checkbox from '../atoms/Checkbox.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import Modal from './Modal.svelte';
  import {
    libraryMissingLocate,
    libraryMissingLocateCancel,
    libraryMissingTwins,
    libraryMissingTwinsMerge,
    libraryRelocateApplyLocated,
    listen,
    selectFolder,
    showToast,
    t,
  } from '../lib/library-bridge.js';
  import { forgetAssetAvailability } from '../lib/library/library-availability.svelte.js';
  import { setBrowserLocation } from '../lib/library/library-browser.svelte.js';
  import { bumpLibraryData, clearLibraryFilter } from '../lib/library/library-filter.svelte.js';
  import {
    closeMissingPanel,
    loadMissingGroups,
    markMissingDirectory,
    missingGroups,
    missingPanel,
  } from '../lib/library/library-missing.svelte.js';

  // The missing review as a side panel, mounted once for the whole library: it
  // stays open while the folder browser shows a folder's photos, and it finds
  // the files itself before asking for a folder. One search widens on its own,
  // from renamed drives to every mounted volume, and can be stopped keeping
  // what it found; picking a folder is the fallback, not the first step.
  // A photo the catalog already holds as another photo (a twin) is known
  // without any disk: it is merged into that photo or removed, never searched.
  const PAGE = 60;
  const CARRY_KEYS = ['rating', 'collections', 'keywords', 'develop', 'lightroom', 'manual'];
  const STATE_KEY = {
    offline: 'catalog.missingStateOffline',
    unreachable: 'catalog.missingStateUnreachable',
  };

  let shown = $state(PAGE);
  let checked = $state(new Set());
  let searching = $state(false);
  let applying = $state(false);
  let result = $state(null);
  let error = $state('');
  let progress = $state(null);
  let twins = $state(new Map());
  let confirmMerge = $state(false);
  let merging = $state(false);

  const keyOf = (group) => `${group.state}|${group.directory}`;
  const groups = $derived(missingGroups.groups);
  const total = $derived(groups.reduce((sum, group) => sum + group.count, 0));
  const checkedGroups = $derived(groups.filter((group) => checked.has(keyOf(group))));
  const checkedCount = $derived(checkedGroups.reduce((sum, group) => sum + group.count, 0));
  const scopeIds = $derived((checkedGroups.length ? checkedGroups : groups).flatMap((group) => group.assetIds));
  const foundIds = $derived(new Set((result?.matches || []).map((match) => match.asset_id)));
  const stillMissing = $derived(
    result ? scopeIds.filter((id) => !foundIds.has(id) && !twins.has(id)).length - (result.catalogued?.length ?? 0) : 0,
  );
  const checkedTwins = $derived(
    checkedGroups.flatMap((group) => group.assetIds).map((id) => twins.get(id)).filter(Boolean),
  );
  const mergeable = $derived(checkedTwins.filter((twin) => !twin.carries.manual && !twin.carries.develop));
  const carried = $derived(
    CARRY_KEYS.map((key) => ({ key, count: checkedTwins.filter((twin) => twin.carries[key]).length }))
      .filter((entry) => entry.count > 0)
      .map((entry) => t(`catalog.missingCarry_${entry.key}`, { count: entry.count }))
      .join(', '),
  );
  const volumes = $derived.by(() => {
    const byVolume = new Map();
    for (const group of groups.slice(0, shown)) {
      const entry = byVolume.get(group.volume) || { volume: group.volume, state: group.state, groups: [], count: 0 };
      entry.groups.push(group);
      entry.count += group.count;
      byVolume.set(group.volume, entry);
    }
    return [...byVolume.values()];
  });

  $effect(() => {
    if (typeof listen !== 'function') return undefined;
    let off = null;
    let disposed = false;
    void listen('library-missing-locate-progress', (event) => {
      if (searching) progress = event?.payload ?? null;
    }).then((unlisten) => {
      if (disposed) unlisten?.();
      else off = unlisten;
    });
    return () => {
      disposed = true;
      off?.();
    };
  });

  // Which missing photos are twins, asked again whenever the list changes.
  $effect(() => {
    const ids = missingPanel.open ? groups.flatMap((group) => group.assetIds) : [];
    if (!ids.length) {
      twins = new Map();
      return undefined;
    }
    let live = true;
    void libraryMissingTwins(ids)
      .then((rows) => {
        if (live) twins = new Map((rows || []).map((twin) => [twin.assetId, twin]));
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  $effect(() => {
    if (!missingPanel.open) return;
    shown = PAGE;
    checked = new Set();
    result = null;
    error = '';
    void loadMissingGroups();
  });

  function split(path) {
    const parts = String(path).split(/[\\/]/).filter(Boolean);
    return { name: parts.at(-1) || path, parent: parts.slice(0, -1).join('/') };
  }

  function toggle(group, on) {
    const next = new Set(checked);
    if (on) next.add(keyOf(group));
    else next.delete(keyOf(group));
    checked = next;
    result = null;
  }

  function toggleAll(on) {
    checked = on ? new Set(groups.map(keyOf)) : new Set();
    result = null;
  }

  function foundIn(group) {
    return group.assetIds.reduce((sum, id) => (foundIds.has(id) ? sum + 1 : sum), 0);
  }

  function twinsIn(group) {
    return group.assetIds.reduce((sum, id) => (twins.has(id) ? sum + 1 : sum), 0);
  }

  async function mergeTwins() {
    confirmMerge = false;
    if (!mergeable.length || merging) return;
    merging = true;
    error = '';
    try {
      const picks = mergeable.map((twin) => ({ assetId: twin.assetId, twinAssetId: twin.twinAssetId }));
      const report = await libraryMissingTwinsMerge(picks);
      forgetAssetAvailability(picks.map((pick) => pick.assetId));
      bumpLibraryData();
      checked = new Set();
      result = null;
      showToast(t('catalog.missingMergeDone', { count: report.merged }), 'success');
      if (report.sidecarFailures?.length) {
        showToast(t('catalog.missingMergeSidecars', { count: report.sidecarFailures.length }), 'warning');
      }
      await loadMissingGroups();
    } catch (failure) {
      error = String(failure);
    } finally {
      merging = false;
    }
  }

  function showPhotos(group) {
    markMissingDirectory(group.directory);
    clearLibraryFilter();
    setBrowserLocation('folder', group.directory);
  }

  function removeChecked() {
    const targets = checkedGroups.flatMap((group) => group.assetIds).map((assetId) => ({ asset_id: assetId }));
    window.dispatchEvent(new CustomEvent('redlnx:library-file-action', { detail: { mode: 'remove', targets } }));
  }

  function stageLine(current) {
    if (!current) return t('catalog.missingSearching');
    if (current.stage === 'volumes') {
      return t('catalog.missingStage_volumes', { volumes: current.volumes.join(', ') });
    }
    return t(`catalog.missingStage_${current.stage}`);
  }

  function close() {
    if (searching) void libraryMissingLocateCancel().catch(() => {});
    closeMissingPanel();
  }

  async function locate(scope) {
    if (!scopeIds.length || searching) return;
    searching = true;
    progress = null;
    error = '';
    result = null;
    try {
      result = await libraryMissingLocate(scopeIds, scope);
      if (result?.twins?.length) {
        twins = new Map([...twins, ...result.twins.map((twin) => [twin.assetId, twin])]);
      }
    } catch (failure) {
      error = String(failure);
    } finally {
      searching = false;
    }
  }

  async function locateIn() {
    const path = await selectFolder(null).catch(() => null);
    if (path) await locate({ kind: 'directory', path });
  }

  async function apply() {
    if (!result?.matches?.length || applying) return;
    applying = true;
    error = '';
    try {
      const assetIds = result.matches.map((match) => match.asset_id);
      const picks = result.matches.map((match) => ({ assetId: match.asset_id, newPath: match.new_path }));
      const report = await libraryRelocateApplyLocated(picks);
      forgetAssetAvailability(assetIds);
      bumpLibraryData();
      void loadMissingGroups();
      showToast(t('catalog.relocateDone', { count: Number(report?.changed ?? assetIds.length) }), 'success');
      result = null;
      checked = new Set();
    } catch (failure) {
      error = String(failure);
    } finally {
      applying = false;
    }
  }
</script>

{#if missingPanel.open}
  <aside class="missing-panel" aria-labelledby="missing-panel-title">
    <header>
      <h2 id="missing-panel-title">{t('catalog.missingReviewTitle')}</h2>
      <span class="muted">{t('catalog.missingPhotos', { count: total })}</span>
      <CloseButton label={t('common.close')} onclick={close} />
    </header>

    <div class="find" aria-live="polite">
      {#if searching}
        <div class="find-actions">
          <p class="find-line searching"><Spinner size="1rem" /><span>{stageLine(progress)}</span></p>
          <Button variant="secondary" size="sm" onclick={() => libraryMissingLocateCancel()}>
            {t('catalog.missingScanCancel')}
          </Button>
        </div>
        {#if progress}
          <p class="find-line muted">
            {t('catalog.missingSearchCounts', {
              folders: progress.folders.toLocaleString(),
              found: progress.found,
              total: progress.total,
            })}
          </p>
        {/if}
      {:else if result?.matches.length}
        <p class="find-line">
          <strong>{t('catalog.missingFoundSummary', { found: result.matches.length, total: scopeIds.length })}</strong>
        </p>
        <div class="find-actions">
          <Button variant="ghost" size="sm" disabled={applying} onclick={() => (result = null)}>
            {t('catalog.missingDiscard')}
          </Button>
          <Button variant="primary" size="sm" disabled={applying} onclick={apply}>
            {t('catalog.missingApply', { count: result.matches.length })}
          </Button>
        </div>
      {:else if result}
        <p class="find-line">{t('catalog.missingNoneFound')}</p>
      {:else}
        <div class="find-actions">
          <Button variant="primary" size="sm" disabled={!groups.length} onclick={() => locate({ kind: 'auto' })}>
            {t('catalog.missingFindAuto')}
          </Button>
          <Button variant="ghost" size="sm" disabled={!groups.length} onclick={locateIn}>
            {t('catalog.missingFindIn')}
          </Button>
        </div>
      {/if}
      {#if result && !searching && (result.twins?.length || result.catalogued?.length)}
        <p class="find-line muted">
          {t('catalog.missingTwinsFound', { count: (result.twins?.length ?? 0) + (result.catalogued?.length ?? 0) })}
        </p>
      {/if}
      {#if result && !searching && result.cancelled}
        <p class="find-line muted">{t('catalog.missingStopped')}</p>
      {/if}
      {#if result && !searching && result.unanswered?.length}
        <p class="find-line muted">{t('catalog.missingUnanswered', { volumes: result.unanswered.join(', ') })}</p>
      {/if}
      {#if result && !searching && stillMissing > 0}
        <div class="find-actions widen">
          <span class="muted">{t('catalog.missingStill', { count: stillMissing })}</span>
          <Button variant="ghost" size="sm" disabled={applying} onclick={locateIn}>
            {t('catalog.missingFindIn')}
          </Button>
        </div>
      {/if}
      {#if error}<p class="find-line error">{error}</p>{/if}
    </div>

    <div class="list">
      {#if missingGroups.loading && !groups.length}
        <p class="note"><Spinner size="1rem" />{t('common.working')}</p>
      {:else if missingGroups.error}
        <p class="note error">{missingGroups.error}</p>
      {:else if !groups.length}
        <p class="note">{t('catalog.missingReviewEmpty')}</p>
      {:else}
        <div class="list-head">
          <Checkbox
            ariaLabel={t('catalog.missingSelectAll')}
            checked={checked.size > 0 && checkedGroups.length === groups.length}
            indeterminate={checkedGroups.length > 0 && checkedGroups.length < groups.length}
            onchange={(event) => toggleAll(event.currentTarget.checked)}
          />
          <span>{t('catalog.missingFolders', { count: groups.length })}</span>
        </div>
        {#each volumes as volume (volume.volume)}
          <section>
            <h3>
              <span>{volume.volume}</span>
              {#if STATE_KEY[volume.state]}<em>{t(STATE_KEY[volume.state])}</em>{/if}
            </h3>
            <ul>
              {#each volume.groups as group (keyOf(group))}
                {@const found = result ? foundIn(group) : 0}
                {@const twinned = twinsIn(group)}
                {@const path = split(group.directory)}
                <li class:active={group.directory === missingPanel.directory}>
                  <Checkbox
                    ariaLabel={group.directory}
                    checked={checked.has(keyOf(group))}
                    onchange={(event) => toggle(group, event.currentTarget.checked)}
                  />
                  <button type="button" class="row" title={group.directory} onclick={() => showPhotos(group)}>
                    <strong>{path.name}</strong>
                    <span>{path.parent}</span>
                  </button>
                  <span class="counts">
                    {#if twinned > 0}
                      <span class="count">{t('catalog.missingInCatalog', { count: twinned })}</span>
                    {/if}
                    {#if found > 0}
                      <span class="count hit">{t('catalog.missingFoundGroup', { found, count: group.count })}</span>
                    {:else}
                      <span class="count">{group.count}</span>
                    {/if}
                  </span>
                </li>
              {/each}
            </ul>
          </section>
        {/each}
        {#if groups.length > shown}
          <Button variant="ghost" size="sm" onclick={() => (shown += PAGE)}>
            {t('catalog.missingReviewMore', { count: groups.length - shown })}
          </Button>
        {/if}
      {/if}
    </div>

    {#if checkedGroups.length}
      <footer>
        <div class="footer-info">
          <span class="muted">
            {t('catalog.missingSelected', { folders: checkedGroups.length, photos: checkedCount })}
          </span>
          {#if checkedTwins.length}
            <span class="muted">
              {t('catalog.missingTwinsSelected', { count: checkedTwins.length })}{carried ? `, ${carried}` : ''}
            </span>
          {/if}
        </div>
        <div class="footer-actions">
          {#if mergeable.length}
            <Button variant="secondary" size="sm" disabled={searching || applying || merging} onclick={() => (confirmMerge = true)}>
              {t('catalog.missingMerge', { count: mergeable.length })}
            </Button>
          {/if}
          <Button variant="danger-quiet" size="sm" disabled={searching || applying || merging} onclick={removeChecked}>
            {t('catalog.removeCatalogAction')}
          </Button>
        </div>
      </footer>
    {/if}
  </aside>
{/if}

<Modal
  open={confirmMerge}
  tone="primary"
  kicker={t('catalog.missingReviewTitle')}
  title={t('catalog.missingMergeTitle')}
  message={t('catalog.missingMergeMessage', { count: mergeable.length }) +
    (checkedTwins.length > mergeable.length
      ? ` ${t('catalog.missingMergeManual', { count: checkedTwins.length - mergeable.length })}`
      : '')}
  confirmLabel={t('catalog.missingMerge', { count: mergeable.length })}
  cancelLabel={t('common.cancel')}
  onconfirm={mergeTwins}
  oncancel={() => (confirmMerge = false)}
/>

<style>
  /* Above the library's floating chrome, below every modal. */
  .missing-panel {
    position: fixed;
    top: var(--space-2xl);
    right: var(--space-sm);
    bottom: var(--space-xl);
    z-index: calc(var(--z-float) + 2);
    display: flex;
    width: min(calc(var(--space-xl) * 18), calc(100vw - var(--space-xl) * 2));
    flex-direction: column;
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
    font-family: var(--mono);
  }

  header {
    display: flex;
    align-items: baseline;
    gap: var(--space-xs);
    padding: var(--space-sm) var(--space-sm) var(--space-sm) var(--space-md);
  }

  header :global(button) {
    align-self: center;
    margin-left: auto;
  }

  h2 {
    margin: 0;
    color: var(--text-bright);
    font: 700 var(--fs-md) / 1.2 var(--mono);
  }

  .muted {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .find {
    display: grid;
    gap: var(--space-xs);
    padding: 0 var(--space-md) var(--space-sm);
    border-bottom: 1px solid var(--border);
  }

  .find-line {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .find-line strong {
    color: var(--text-bright);
  }

  .searching {
    flex: 1;
    min-width: 0;
  }

  .searching span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .find-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-xs);
  }

  .widen .muted {
    margin-right: auto;
  }

  .error {
    color: var(--error);
  }

  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-xs) var(--space-sm) var(--space-md);
  }

  .note {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    margin: 0;
    padding: var(--space-xs);
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .list-head,
  li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-xs);
    padding: var(--space-2xs) var(--space-xs);
  }

  .list-head {
    grid-template-columns: auto minmax(0, 1fr);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
  }

  section {
    margin-top: var(--space-xs);
  }

  h3 {
    display: flex;
    align-items: baseline;
    gap: var(--space-xs);
    margin: 0;
    padding: var(--space-2xs) var(--space-xs);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
  }

  h3 span {
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }

  h3 em {
    color: var(--primary);
    font-style: normal;
  }

  ul {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    border-radius: var(--radius);
  }

  li:hover {
    background: var(--surface-hover);
  }

  li.active {
    background: var(--primary-bg);
  }

  .row {
    display: flex;
    align-items: baseline;
    gap: var(--space-xs);
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }

  .row strong {
    flex: none;
    max-width: 70%;
    overflow: hidden;
    color: var(--text-bright);
    font: 600 var(--fs-xs) / 1.3 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* The parent path gives way first; the full path is the row's tooltip. */
  .row span {
    min-width: 0;
    overflow: hidden;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.3 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row:hover strong,
  .row:focus-visible strong {
    color: var(--primary);
    outline: none;
  }

  .count {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .count.hit {
    color: var(--success);
  }

  .counts {
    display: flex;
    gap: var(--space-xs);
  }

  .footer-info {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .footer-actions {
    display: flex;
    flex: none;
    gap: var(--space-xs);
  }

  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-xs) var(--space-sm) var(--space-xs) var(--space-md);
    border-top: 1px solid var(--border);
  }
</style>
