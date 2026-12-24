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
  import CloseButton from '../atoms/CloseButton.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import CollectionPicker from './CollectionPicker.svelte';
  import { showToast, t } from '../lib/library-bridge.js';
  import {
    CULL_CUT_ACTIONS,
    CULL_KEEP_ACTIONS,
    CULL_TABS,
    closeCullCompare,
    cullAssist,
    logCullSessionDecisions,
    openCullCompare,
    runCullAnalysis,
    setCullCutAction,
    setCullIncludeUncertain,
    setCullKeepAction,
    setCullOpen,
    setCullTab,
    toggleCullGroups,
  } from '../lib/library/cull-assist.svelte.js';
  import { gradingChange, saveAssetGrading } from '../lib/library/library-grading.js';
  import { bumpLibraryData } from '../lib/library/library-filter.svelte.js';
  import { addAssetsToCollection } from '../lib/library/collection-membership.js';
  import { selectAllVisible } from '../lib/library/library-selection.svelte.js';
  import { sendAssetsToBatch } from '../lib/library/scope-actions.js';

  // Wall time per photo measured on a wedding (2,557 RAF, 16 threads, spinning
  // disk); photos with evidence already cached cost nothing.
  const SECONDS_PER_PHOTO = 0.1;

  let { view = null } = $props();

  let applying = $state(false);
  let applyOpen = $state(false);
  let collectionPickerOpen = $state(false);
  let applyAnchorEl = $state(null);

  const total = $derived(cullAssist.hits.length);
  const pending = $derived(cullAssist.unscored);
  const progressPct = $derived(
    cullAssist.progress.total > 0
      ? Math.min(100, Math.round((cullAssist.progress.current / cullAssist.progress.total) * 100))
      : 0,
  );
  const estimate = $derived.by(() => {
    const seconds = pending * SECONDS_PER_PHOTO;
    if (seconds < 60) return t('catalog.smartCullUnderMinute');
    return t('catalog.smartCullMinutes', { count: Math.round(seconds / 60) });
  });
  const comparing = $derived(Boolean(cullAssist.compareSeries));

  function toggleBurstCompare() {
    if (comparing) {
      closeCullCompare();
      return;
    }
    const first = view?.bursts?.[0];
    if (first) openCullCompare(first.series);
  }
  const keepAssets = $derived((view?.keepEntries || []).map((entry) => entry.asset));
  const cutAssets = $derived((view?.cutEntries || []).map((entry) => entry.asset));
  const uncertainCount = $derived(view?.counts?.uncertain ?? 0);
  const canApplyCatalog = $derived(
    (cullAssist.keepAction !== 'none' && keepAssets.length > 0) ||
      (cullAssist.cutAction !== 'none' && cutAssets.length > 0),
  );

  function actionLabel(action) {
    if (action === 'none') return t('catalog.smartCullApplyNone');
    if (action === 'pick') return t('catalog.smartCullApplyPick');
    if (action === 'reject') return t('catalog.smartCullApplyReject');
    if (action === 'star1') return t('catalog.smartCullApplyStar', { count: 1 });
    if (action === 'star2') return t('catalog.smartCullApplyStar', { count: 2 });
    if (action === 'star3') return t('catalog.smartCullApplyStar', { count: 3 });
    if (action === 'star5') return t('catalog.smartCullApplyStar', { count: 5 });
    return action;
  }

  function actionToChange(action) {
    if (action === 'pick') return gradingChange('flag', 1);
    if (action === 'reject') return gradingChange('flag', -1);
    if (action === 'star1') return gradingChange('rating', 1);
    if (action === 'star2') return gradingChange('rating', 2);
    if (action === 'star3') return gradingChange('rating', 3);
    if (action === 'star5') return gradingChange('rating', 5);
    return null;
  }

  async function analyze() {
    try {
      await runCullAnalysis();
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  // Assist-only: writes only what the photographer chose (flags/stars) on an
  // explicit Apply click. Nothing is ever moved or deleted.
  async function applyToCatalog() {
    if (!canApplyCatalog || applying) return;
    applying = true;
    try {
      const parts = [];
      const keepChange = actionToChange(cullAssist.keepAction);
      if (keepChange && keepAssets.length) {
        const { count } = await saveAssetGrading(keepAssets, keepChange);
        if (count) parts.push(`${count} ${actionLabel(cullAssist.keepAction)}`);
      } else {
        logCullSessionDecisions(keepAssets, 'keep');
      }
      const cutChange = actionToChange(cullAssist.cutAction);
      if (cutChange && cutAssets.length) {
        const { count } = await saveAssetGrading(cutAssets, cutChange);
        if (count) parts.push(`${count} ${actionLabel(cullAssist.cutAction)}`);
      } else {
        logCullSessionDecisions(cutAssets, 'drop');
      }
      bumpLibraryData({ folders: false });
      if (parts.length) {
        showToast(t('catalog.smartCullApplyDone', { summary: parts.join(', ') }), 'success');
      }
      applyOpen = false;
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      applying = false;
    }
  }

  function sendKeepToBatch() {
    if (!keepAssets.length) return;
    logCullSessionDecisions(keepAssets, 'keep');
    logCullSessionDecisions(cutAssets, 'drop');
    applyOpen = false;
    const outcome = sendAssetsToBatch(keepAssets);
    if (outcome.error) showToast(t(`catalog.${outcome.error}`), 'warning');
  }

  function selectKeepAndClose() {
    if (!keepAssets.length) return;
    applyOpen = false;
    selectAllVisible(keepAssets);
    setCullOpen(false);
  }

  async function addKeepToCollection(collectionId, name) {
    collectionPickerOpen = false;
    applyOpen = false;
    const ids = [...new Set(keepAssets.map((asset) => String(asset.asset_id)).filter(Boolean))];
    if (!ids.length) return;
    const ok = await addAssetsToCollection(collectionId, name, ids);
    if (ok) {
      logCullSessionDecisions(keepAssets, 'keep');
      logCullSessionDecisions(cutAssets, 'drop');
    }
  }

  function handleWindowPointerDown(event) {
    if (!applyOpen) return;
    if (applyAnchorEl?.contains(event.target)) return;
    applyOpen = false;
    collectionPickerOpen = false;
  }

  function handleWindowKeyDown(event) {
    if (!applyOpen || event.key !== 'Escape') return;
    event.stopPropagation();
    if (collectionPickerOpen) collectionPickerOpen = false;
    else applyOpen = false;
  }
</script>

<svelte:window onpointerdown={handleWindowPointerDown} onkeydown={handleWindowKeyDown} />

<section class="smart-cull-deck" aria-label={t('catalog.smartCull')}>
  {#if !cullAssist.active || cullAssist.analyzing}
    <div class="deck-row">
      <div class="deck-lead">
        <svg class="deck-icon" viewBox="0 0 16 16" aria-hidden="true">
          <path d="M2 5.5V2.5H5M11 2.5H14V5.5M14 10.5V13.5H11M5 13.5H2V10.5" />
          <path d="M5.5 8.2L7.3 10L10.8 6.2" />
        </svg>
        <span class="deck-kicker">{t('catalog.smartCull')}</span>
        <span class="deck-sep" aria-hidden="true">,</span>
        <strong class="deck-count">{t('catalog.smartCullPhotos', { count: total })}</strong>
        <span class="deck-meta">
          {#if cullAssist.analyzing}
            {t('catalog.smartCullAnalyzing', {
              current: cullAssist.progress.current,
              total: cullAssist.progress.total,
            })}
          {:else}
            {pending ? t('catalog.smartCullPending', { count: pending }) : t('catalog.smartCullReady')},
            {estimate}
          {/if}
        </span>
      </div>
      <div class="deck-actions">
        {#if !cullAssist.analyzing}
          <Button variant="primary" size="sm" disabled={!total} onclick={analyze}>
            {t('catalog.smartCullAnalyze')}
          </Button>
        {/if}
        <CloseButton
          label={t('common.close')}
          disabled={cullAssist.analyzing}
          onclick={() => setCullOpen(false)}
        />
      </div>
    </div>
    {#if cullAssist.analyzing}
      <div
        class="deck-progress"
        role="progressbar"
        aria-valuemin="0"
        aria-valuemax={Math.max(cullAssist.progress.total, 1)}
        aria-valuenow={cullAssist.progress.current}
      >
        <div class="deck-progress-fill" style:--cull-pct={`${progressPct}%`}></div>
      </div>
    {/if}
  {:else if view}
    <div class="deck-row">
      <div class="deck-tabs" role="tablist" aria-label={t('catalog.smartCull')}>
        {#each CULL_TABS as tab (tab)}
          {@const count = view.counts[tab] ?? 0}
          <button
            type="button"
            role="tab"
            class="deck-tab"
            class:active={cullAssist.tab === tab}
            class:empty={count === 0}
            aria-selected={cullAssist.tab === tab}
            onclick={() => setCullTab(tab)}
          >
            <span class="tab-label">{t(`catalog.smartCullTab.${tab}`)}</span>
            <span class="tab-count">{count}</span>
          </button>
        {/each}
      </div>

      <div class="deck-controls">
        {#if view.hasBursts}
          <button
            type="button"
            class="deck-chip"
            class:active={comparing}
            aria-pressed={comparing}
            onclick={toggleBurstCompare}
          >
            {t('catalog.smartCullBursts')}
            <span class="chip-count">{view.bursts.length}</span>
          </button>
        {/if}

        {#if view.hasGroups}
          <button
            type="button"
            class="deck-chip"
            class:active={cullAssist.groupsOnly}
            aria-pressed={cullAssist.groupsOnly}
            onclick={toggleCullGroups}
          >
            {t('catalog.smartCullGroups')}
            <span class="chip-count">{view.counts.groups}</span>
          </button>
        {/if}

        {#if pending > 0}
          <button type="button" class="deck-chip" onclick={analyze}>
            {t('catalog.smartCullMore', { count: pending })}
          </button>
        {/if}

        <span class="deck-divider" aria-hidden="true"></span>

        <div class="apply-anchor" bind:this={applyAnchorEl}>
          <Button
            variant="primary"
            size="sm"
            selected={applyOpen}
            aria-expanded={applyOpen}
            aria-haspopup="dialog"
            onclick={() => {
              applyOpen = !applyOpen;
              if (!applyOpen) collectionPickerOpen = false;
            }}
          >
            {t('catalog.smartCullApply')}
          </Button>

          {#if applyOpen}
            <div class="apply-popover" role="dialog" aria-label={t('catalog.smartCullApply')}>
              {#if collectionPickerOpen}
                <CollectionPicker
                  title={t('catalog.smartCullApplyCollection', { count: keepAssets.length })}
                  onpick={addKeepToCollection}
                  onclose={() => (collectionPickerOpen = false)}
                />
              {:else}
                <div class="apply-section">
                  <div class="apply-row">
                    <span class="apply-label">
                      {t('catalog.smartCullApplyKeep', { count: keepAssets.length })}
                    </span>
                    <div class="apply-choices" role="group">
                      {#each CULL_KEEP_ACTIONS as action (action)}
                        <button
                          type="button"
                          class="choice-btn"
                          class:active={cullAssist.keepAction === action}
                          aria-pressed={cullAssist.keepAction === action}
                          onclick={() => setCullKeepAction(action)}
                        >
                          {actionLabel(action)}
                        </button>
                      {/each}
                    </div>
                  </div>

                  <div class="apply-row">
                    <span class="apply-label">
                      {t('catalog.smartCullApplyCut', { count: cutAssets.length })}
                    </span>
                    <div class="apply-choices" role="group">
                      {#each CULL_CUT_ACTIONS as action (action)}
                        <button
                          type="button"
                          class="choice-btn"
                          class:active={cullAssist.cutAction === action}
                          aria-pressed={cullAssist.cutAction === action}
                          onclick={() => setCullCutAction(action)}
                        >
                          {actionLabel(action)}
                        </button>
                      {/each}
                    </div>
                  </div>

                  {#if uncertainCount > 0}
                    <label class="apply-check">
                      <input
                        type="checkbox"
                        checked={cullAssist.includeUncertainInCut}
                        onchange={(event) => setCullIncludeUncertain(event.currentTarget.checked)}
                      />
                      <span>{t('catalog.smartCullApplyIncludeUncertain', { count: uncertainCount })}</span>
                    </label>
                  {/if}

                  <Button
                    variant="primary"
                    size="sm"
                    block
                    disabled={applying || !canApplyCatalog}
                    onclick={applyToCatalog}
                  >
                    {#if applying}
                      <Spinner size="var(--space-sm)" />
                    {:else}
                      {t('catalog.smartCullApplyCommit')}
                    {/if}
                  </Button>
                </div>

                {#if keepAssets.length > 0}
                  <div class="apply-exits">
                    <button type="button" class="exit-btn" onclick={sendKeepToBatch}>
                      {t('catalog.smartCullApplyBatch', { count: keepAssets.length })}
                    </button>
                    <button
                      type="button"
                      class="exit-btn"
                      onclick={() => (collectionPickerOpen = true)}
                    >
                      {t('catalog.smartCullApplyCollection', { count: keepAssets.length })}
                    </button>
                    <button type="button" class="exit-btn" onclick={selectKeepAndClose}>
                      {t('catalog.smartCullApplySelect', { count: keepAssets.length })}
                    </button>
                  </div>
                {/if}
              {/if}
            </div>
          {/if}
        </div>

        <CloseButton label={t('common.close')} onclick={() => setCullOpen(false)} />
      </div>
    </div>
  {/if}
</section>

<style>
  .smart-cull-deck {
    position: relative;
    z-index: 2;
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    margin-bottom: var(--space-sm);
    padding: var(--space-2xs) 0 var(--space-xs);
    border-bottom: 1px solid var(--border);
  }

  .deck-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs) var(--space-sm);
  }

  .deck-lead,
  .deck-actions,
  .deck-tabs,
  .deck-controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-xs);
  }

  .deck-icon {
    flex: none;
    width: var(--fs-md);
    height: var(--fs-md);
    color: var(--text-muted);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .deck-kicker {
    color: var(--text-bright);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .deck-sep {
    color: var(--border-light);
  }

  .deck-count {
    color: var(--text-bright);
    font: 700 var(--fs-xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .deck-meta {
    color: var(--text-muted);
    font: 500 var(--fs-xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .deck-progress {
    width: 100%;
    height: 2px;
    overflow: hidden;
    background: var(--progress-track-bg);
  }

  .deck-progress-fill {
    width: var(--cull-pct, 0%);
    height: 100%;
    background: var(--primary);
    transition: width var(--dur-fast) var(--ease-out);
  }

  .deck-tab {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-2xs) var(--space-3xs);
    background: transparent;
    color: var(--text-muted);
    border: 0;
    border-bottom: 2px solid transparent;
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
  }

  .deck-tab.empty:not(.active) {
    opacity: 0.42;
  }

  .deck-tab:hover {
    color: var(--text-bright);
  }

  .deck-tab.active {
    color: var(--text-bright);
    border-bottom-color: var(--text-bright);
  }

  .tab-count {
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .deck-tab.active .tab-count {
    color: var(--text);
  }

  .deck-chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-xs);
    background: transparent;
    color: var(--text-muted);
    border: 0;
    border-radius: var(--radius-sm);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .deck-chip:hover {
    color: var(--text-bright);
    background: var(--surface-hover);
  }

  .deck-chip.active {
    color: var(--text-bright);
    background: var(--bg-elevated);
  }

  .chip-count {
    opacity: 0.75;
    font-variant-numeric: tabular-nums;
  }

  .deck-divider {
    width: 1px;
    height: var(--space-md);
    background: var(--border);
  }

  .apply-anchor {
    position: relative;
  }

  .apply-popover {
    position: absolute;
    top: calc(100% + var(--space-2xs));
    right: 0;
    z-index: var(--z-float);
    width: min(21rem, 90vw);
    padding: var(--space-sm);
    background: var(--bg-elevated);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    box-shadow: var(--modal-shadow);
  }

  .apply-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
  }

  .apply-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
  }

  .apply-label {
    color: var(--text);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .apply-choices {
    display: inline-flex;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    overflow: hidden;
  }

  .choice-btn {
    padding: var(--space-3xs) var(--space-xs);
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .choice-btn + .choice-btn {
    border-left: 1px solid var(--border);
  }

  .choice-btn:hover {
    color: var(--text-bright);
  }

  .choice-btn.active {
    color: var(--text-bright);
    background: var(--bg-elevated);
  }

  .apply-check {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.2 var(--mono);
    cursor: pointer;
  }

  .apply-check input {
    margin: 0;
    accent-color: var(--text-bright);
  }

  .apply-exits {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    margin-top: var(--space-xs);
    padding-top: var(--space-xs);
    border-top: 1px solid var(--border);
  }

  .exit-btn {
    width: 100%;
    padding: var(--space-2xs) var(--space-xs);
    text-align: left;
    background: transparent;
    color: var(--text);
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-wide);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
  }

  .exit-btn:hover {
    color: var(--text-bright);
    background: var(--surface-hover);
    border-color: var(--border);
  }

  .deck-tab:focus-visible,
  .deck-chip:focus-visible,
  .choice-btn:focus-visible,
  .exit-btn:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
</style>
