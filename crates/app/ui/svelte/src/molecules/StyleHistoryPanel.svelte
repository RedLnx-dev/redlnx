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
  import Button from '../atoms/Button.svelte';
  import TabStrip from '../TabStrip.svelte';
  import {
    formatShiftValue,
    normalizeLearningGroups,
    styleLearningMode,
  } from '../lib/alter-ego-bridge.js';
  import { t } from '../lib/styles-bridge.js';

  // Styles, History: whether the style learns, what it learned from the
  // photographer's corrections, and the earlier versions to go back to.
  let {
    style,
    detail = null,
    learning = null,
    isPersonal = false,
    busy = false,
    onlock,
    onresume,
    onclearshifts,
    onclearlever,
    onrestoreversion,
  } = $props();

  let activeGroupId = $state('');

  const locked = $derived(styleLearningMode(style) === 'locked');
  const groups = $derived(normalizeLearningGroups(learning, isPersonal ? null : style?.id));
  const activeGroup = $derived(groups.find((g) => g.id === activeGroupId) || groups[0] || null);
  const activeLevers = $derived(activeGroup?.levers || []);
  const waitingLevers = $derived(activeGroup?.waiting || []);
  // The levers seen in one set so far, by photos: named, not listed one by one.
  const waitingNames = $derived.by(() => {
    const named = waitingLevers
      .filter((item) => formatShiftValue(item.key, item.shift).replace(/[^1-9]/g, ''))
      .sort((a, b) => (b.photos || 0) - (a.photos || 0))
      .map((item) => leverLabel(item.key));
    const shown = named.slice(0, 4).join(', ');
    return named.length > 4 ? `${shown} +${named.length - 4}` : shown;
  });
  const versions = $derived(Array.isArray(detail?.versions) ? detail.versions : []);

  $effect(() => {
    void style?.id;
    untrack(() => {
      activeGroupId = '';
    });
  });

  function leverLabel(key) {
    const map = {
      exposure: 'manualEdit.basic.exposure',
      contrast: 'manualEdit.basic.contrast',
      highlights: 'manualEdit.basic.highlights',
      shadows: 'manualEdit.basic.shadows',
      whites: 'manualEdit.basic.whites',
      blacks: 'manualEdit.basic.blacks',
      clarity: 'manualEdit.basic.clarity',
      texture: 'manualEdit.basic.texture',
      vibrance: 'manualEdit.basic.vibrance',
      saturation: 'manualEdit.basic.saturation',
      temperature: 'manualEdit.basic.temperature',
      tint: 'manualEdit.basic.tint',
      sharpness: 'manualEdit.masks.adjustments.sharpness',
    };
    const path = map[key];
    return path ? t(path) : key.replaceAll('_', ' ');
  }

  const VERSION_LABELS = {
    training: 'styles.versionTrained',
    lock: 'styles.versionBeforeStop',
    restore: 'styles.versionBeforeGoBack',
  };
  const versionLabel = (label) => (VERSION_LABELS[label] ? t(VERSION_LABELS[label]) : label);

  function formatDate(raw) {
    if (!raw) return '';
    const d = new Date(raw);
    return Number.isNaN(d.getTime()) ? String(raw) : d.toLocaleDateString();
  }

</script>

<div class="sh-wrap">
  <section class="sh-banner" class:locked>
    <div class="sh-banner-copy">
      <strong>{locked ? t('styles.learnOffTitle') : t('styles.learnOnTitle')}</strong>
      <p>{locked ? t('styles.learnOffBody') : t('styles.learnOnBody')}</p>
    </div>
    <div class="sh-banner-actions">
      {#if locked}
        <Button size="sm" variant="secondary" disabled={busy} onclick={onresume}>{t('styles.learnResume')}</Button>
      {:else if !isPersonal}
        <Button size="sm" variant="secondary" disabled={busy} onclick={onlock}>{t('styles.learnStop')}</Button>
      {/if}
    </div>
  </section>

  <section class="sh-card">
    <header class="sh-card-head">
      <h4>{t('styles.learnedTitle')}</h4>
      {#if groups.length > 1}
        <div class="sh-tabs">
          <TabStrip
            tabs={groups.map((group) => ({
              key: group.id,
              label: group.isBw ? t('styles.historyBwGroup') : t('styles.historyColorGroup'),
            }))}
            active={activeGroup?.id ?? ''}
            onselect={(key) => (activeGroupId = key)}
          />
        </div>
      {/if}
    </header>

    {#if activeLevers.length > 0}
      <ul class="sh-shift-list">
        {#each activeLevers as item (item.key)}
          <li class="sh-shift-row">
            <div class="sh-shift-main">
              <span class="sh-shift-name">{leverLabel(item.key)}</span>
              {#if item.light}
                <span class="sh-tile-tag">{t('styles.historyFollowsLight')}</span>
              {/if}
            </div>
            <span class="sh-shift-meta">{t('styles.learnedFrom', { photos: item.photos || 0, jobs: item.jobs || 0 })}</span>
            <output class="sh-shift-val">{formatShiftValue(item.key, item.shift)}</output>
            <button
              type="button"
              class="sh-clear-one"
              disabled={busy}
              title={t('styles.learnedForgetOne')}
              aria-label={t('styles.learnedForgetOne')}
              onclick={() => onclearlever?.(item.key)}
            >
              <svg viewBox="0 0 12 12" width="10" height="10" aria-hidden="true">
                <path d="M2.5 2.5 9.5 9.5M9.5 2.5 2.5 9.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
              </svg>
            </button>
          </li>
        {/each}
      </ul>
      <div class="sh-card-foot">
        <Button size="sm" variant="ghost" disabled={busy} onclick={onclearshifts}>{t('styles.learnedForgetAll')}</Button>
      </div>
    {:else}
      <p class="sh-empty">{t('styles.learnedNothing')}</p>
    {/if}

    {#if waitingNames}
      <p class="sh-muted">{t('styles.learnedSeenOnce', { levers: waitingNames })}</p>
    {/if}
  </section>

  {#if !isPersonal && versions.length > 0}
    <section class="sh-card">
      <header class="sh-card-head">
        <h4>{t('styles.versionsTitle')}</h4>
      </header>
      <ul class="sh-version-list">
        {#each versions as version (version.id)}
          <li class="sh-version-row">
            <span class="sh-version-name">{versionLabel(version.label)}</span>
            <span class="sh-muted">{formatDate(version.created_at)}</span>
            <Button size="sm" variant="ghost" disabled={busy} onclick={() => onrestoreversion?.(version)}>
              {t('styles.versionGoBack')}
            </Button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</div>

<style>
  .sh-wrap {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    min-width: 0;
  }

  .sh-banner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-sm) var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }

  .sh-banner.locked {
    border-color: var(--border-light);
  }

  .sh-banner-copy strong {
    display: block;
    color: var(--text-bright);
    font: 700 var(--fs-xs) / 1.2 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  .sh-banner-copy p {
    margin: var(--space-3xs) 0 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .sh-banner-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-xs);
  }

  .sh-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    padding: var(--space-sm) var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    min-width: 0;
  }

  .sh-card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
  }

  .sh-card-head h4,
  .sh-card-foot {
    display: flex;
    justify-content: flex-end;
  }

  .sh-version-list {
    display: grid;
    gap: var(--space-3xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .sh-version-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-3xs) var(--space-xs);
    border-radius: var(--radius-sm);
  }

  .sh-version-row:hover {
    background: var(--surface-hover);
  }

  .sh-version-name {
    color: var(--text-bright);
    font-size: var(--fs-sm);
  }

  .sh-tabs {
    min-width: calc(var(--space-xl) * 4);
  }

  .sh-shift-list {
    display: grid;
    gap: var(--space-3xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .sh-shift-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto auto;
    align-items: center;
    gap: var(--space-xs);
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    font-family: var(--mono);
  }

  .sh-shift-row:hover {
    background: var(--surface-hover);
  }

  .sh-shift-main {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
  }

  .sh-shift-name {
    overflow: hidden;
    color: var(--text);
    font-size: var(--fs-2xs);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .sh-tile-tag {
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
    color: var(--text-muted);
    font: 600 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }

  .sh-shift-meta {
    color: var(--text-muted);
    font-size: var(--fs-3xs);
    font-variant-numeric: tabular-nums;
  }

  .sh-shift-val {
    color: var(--success);
    font-size: var(--fs-2xs);
    font-weight: 700;
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  .sh-clear-one {
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .sh-clear-one:hover {
    border-color: var(--border-light);
    background: var(--bg-input);
    color: var(--text-bright);
  }

  .sh-empty {
    margin: 0;
    padding: var(--space-md);
    border: 1px dashed var(--border);
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-align: center;
  }

  .sh-muted {
    margin: 0;
    color: var(--text-muted);
    font: 400 var(--fs-2xs) / 1.3 var(--mono);
  }

</style>
