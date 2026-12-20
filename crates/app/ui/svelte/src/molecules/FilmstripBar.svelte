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
  // The develop filmstrip's toolbar: the dock grip and the count, what the strip
  // shows (filter and order), then the tools that act on the photos - grading,
  // the marks, and the clipboard. The strip owns the state; the bar reports.
  import ClipboardPicker from './ClipboardPicker.svelte';
  import LibraryGradingPicker from './LibraryGradingPicker.svelte';
  import QuickFilterChips from './QuickFilterChips.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import Tooltip from '../atoms/Tooltip.svelte';
  import { t } from '../lib/i18n.js';
  import { pasteSummaryText } from '../lib/status-echo.js';
  import { subscribeClipboardHistory } from '../../features/settings-clipboard.js';
  import {
    resetTrayFilter,
    setTrayFilterEnabled,
    setTrayRating,
    toggleTrayFilter,
    trayFilter,
    trayFilterSet,
  } from '../lib/tray-filter.svelte.js';

  let {
    side = false,
    docking = false,
    countLabel = '',
    sortLabel = '',
    grading = null,
    gradingBusy = false,
    markedCount = 0,
    hasPhoto = false,
    hasClipboard = false,
    canPaste = false,
    pasteBusy = false,
    // In Mood the clipboard is the tool that carries an edit to other photos.
    mood = false,
    ondockstart,
    ondockmove,
    ondockend,
    ondockkey,
    onsort,
    ongrade,
    onclear,
    oncopy,
    onpaste,
    onpasteoptions,
  } = $props();

  // What the next paste carries, so the button never has to be trusted blindly.
  let history = $state({ entries: [], activeId: null, controls: [] });
  $effect(() => subscribeClipboardHistory((value) => (history = value)));
  const summary = $derived.by(() => {
    const entry = history.entries.find((item) => item.id === history.activeId);
    return entry ? pasteSummaryText(entry.selection, history.controls) : null;
  });
  const pasteTip = $derived.by(() => {
    if (!canPaste) return hasClipboard ? t('manualEdit.selectionTray.pasteHint') : t('catalog.menuClipboardEmpty');
    if (!summary?.count) return t('manualEdit.pasteSettings.pasteNothing');
    return t('manualEdit.pasteSettings.pasteCarries', { groups: summary.labels.join(', ') });
  });
</script>

<div class="selection-bar" class:side>
  <button
    class="selection-grip"
    class:is-dragging={docking}
    type="button"
    aria-label={t('manualEdit.selectionTray.dock')}
    onpointerdown={ondockstart}
    onpointermove={ondockmove}
    onpointerup={ondockend}
    onpointercancel={ondockend}
    onkeydown={ondockkey}
  >
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <circle cx="6" cy="4" r="1" />
      <circle cx="10" cy="4" r="1" />
      <circle cx="6" cy="8" r="1" />
      <circle cx="10" cy="8" r="1" />
      <circle cx="6" cy="12" r="1" />
      <circle cx="10" cy="12" r="1" />
    </svg>
  </button>

  <span class="selection-count">{countLabel}</span>

  <!-- What the strip shows: the filter and the order, boxed together so the
       stars here never read as the stars that grade the photo. -->
  <span class="selection-view">
    <QuickFilterChips
      compact
      label={t('manualEdit.selectionTray.filter')}
      value={trayFilter.quick}
      enabled={trayFilter.enabled}
      onenabledchange={setTrayFilterEnabled}
      ontoggle={toggleTrayFilter}
      onrating={setTrayRating}
      onclear={resetTrayFilter}
      canClear={trayFilterSet()}
    />
    <button
      class="selection-sort"
      class:is-set={!!sortLabel}
      type="button"
      aria-haspopup="menu"
      aria-label={t('manualEdit.selectionTray.order')}
      onclick={onsort}
    >
      <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
        <path d="M5 2.5v11M2.5 11 5 13.5 7.5 11M11 13.5v-11M8.5 5 11 2.5 13.5 5" fill="none" stroke="currentColor" stroke-width="1.4" />
      </svg>
      {#if sortLabel}<span>{sortLabel}</span>{/if}
    </button>
  </span>

  <span class="selection-bar-gap"></span>

  {#if grading}
    <span class="selection-group">
      <span class="selection-group-label">
        {markedCount
          ? t('manualEdit.selectionTray.rateMany', { n: markedCount })
          : t('manualEdit.selectionTray.ratePhoto')}
      </span>
      <LibraryGradingPicker
        rating={grading.rating ?? 0}
        color={grading.color ?? 0}
        flag={grading.flag ?? 0}
        busy={gradingBusy}
        onchange={ongrade}
      />
    </span>
  {/if}

  {#if markedCount}
    <span class="selection-picked">
      {t('manualEdit.selectionTray.selected', { n: markedCount })}
    </span>
    <Tooltip text={t('catalog.selectionClear')} placement="top">
      <button
        class="selection-icon"
        type="button"
        aria-label={t('catalog.selectionClear')}
        onclick={onclear}
      >
        <MenuIcon name="clear-selection" size={13} />
      </button>
    </Tooltip>
  {/if}

  <span class="selection-clip" class:is-prominent={mood}>
    <button
      class="selection-clip-btn"
      type="button"
      disabled={!hasPhoto}
      onclick={oncopy}
    >
      <MenuIcon name="copy" size={13} />
      <span>{t('manualEdit.selectionTray.copy')}</span>
    </button>
    <ClipboardPicker disabled={pasteBusy} />
    <Tooltip text={pasteTip} placement="top">
      <button
        class="selection-clip-btn is-wide"
        type="button"
        disabled={!canPaste || pasteBusy}
        onclick={onpaste}
      >
        <MenuIcon name="paste" size={13} />
        <span>
          {markedCount
            ? t('manualEdit.selectionTray.pasteTo', { n: markedCount })
            : t('manualEdit.selectionTray.paste')}
        </span>
        {#if summary}<span class="selection-clip-count" class:is-empty={!summary.count}>{t('manualEdit.pasteSettings.pasteCount', { selected: summary.count, total: summary.total })}</span>{/if}
      </button>
    </Tooltip>
    <Tooltip text={t('manualEdit.pasteSettings.options')} placement="top">
      <button type="button" class="selection-clip-btn" disabled={!canPaste || pasteBusy} aria-label={t('manualEdit.pasteSettings.options')} onclick={onpasteoptions}><MenuIcon name="develop" size={13} /></button>
    </Tooltip>
  </span>
</div>

<style>
  .selection-bar {
    display: flex;
    flex: none;
    flex-wrap: nowrap;
    overflow-x: auto;
    scrollbar-width: none;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
    min-height: var(--space-lg);
    margin-top: var(--space-2xs);
    padding-block: var(--space-xs);
    padding-inline: var(--space-xs);
    row-gap: var(--space-3xs);
  }
  .selection-bar::-webkit-scrollbar { display: none; }
  .selection-bar > :global(*) { flex-shrink: 0; }
  .selection-bar.side { flex-wrap: wrap; }
  /* Docked to a side the bar is a column: one tool per row, full width, and
     the grading row keeps its label (it is what tells it from the filter row
     above, which uses the same glyphs). */
  .side .selection-bar-gap { display: none; }
  .side .selection-view,
  .side .selection-group,
  .side .selection-clip {
    flex: 1 1 100%;
    justify-content: space-between;
  }
  .side .selection-group-label { display: inline; }
  .side .selection-clip :global(.clipboard-picker) { flex: 1 1 auto; }
  .side .selection-clip { --clipboard-width: 100%; }
  @container filmstrip (max-width: 1100px) {
    .selection-bar { --clipboard-width: 8rem; }
    .selection-sort > span { display: none; }
  }
  @container filmstrip (max-width: 850px) {
    .selection-bar { --clipboard-width: 4rem; gap: var(--space-3xs); }
    .selection-group-label { display: none; }
    .selection-clip-btn > span { display: none; }
  }
  .selection-bar-gap {
    flex: 1 1 auto;
    min-width: 0;
  }
  .selection-count {
    flex: none;
    color: var(--text-muted);
    font: var(--fs-2xs) / 1 var(--mono);
    white-space: nowrap;
  }
  .selection-view {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: 0 var(--space-2xs) 0 var(--space-3xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
  }
  .selection-sort {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    height: var(--space-lg);
    padding: 0 0 0 var(--space-2xs);
    border: 0;
    border-left: 1px solid var(--border);
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
  }
  .selection-sort:hover,
  .selection-sort:focus-visible,
  .selection-sort.is-set {
    color: var(--primary);
    outline: none;
  }
  .selection-picked {
    color: var(--primary);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    white-space: nowrap;
  }
  /* The stars that GRADE and the stars that FILTER are the same glyph a few
     centimetres apart. Each group says what it does, and the clipboard pair is
     boxed, so the bar reads as three tools instead of one row of icons. */
  .selection-group {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
  }
  .selection-group-label {
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    white-space: nowrap;
  }
  .selection-clip {
    display: inline-flex;
    align-items: center;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
  }
  /* In Mood the clipboard is the tool: tinted and ringed whole. */
  .selection-clip.is-prominent {
    border-color: var(--primary-border);
    background: var(--primary-bg);
  }
  .selection-clip.is-prominent .selection-clip-btn:enabled {
    color: var(--text-bright);
  }
  .selection-clip-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    min-width: var(--space-lg);
    height: var(--space-lg);
    padding: 0 var(--space-2xs);
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
  }
  .selection-clip-btn.is-wide {
    box-shadow: inset 1px 0 0 var(--border);
  }
  .selection-clip-count {
    color: var(--text-muted);
    font-weight: 600;
    letter-spacing: 0;
  }
  .selection-clip-count.is-empty {
    color: var(--warning);
  }
  .selection-clip-btn:hover:enabled .selection-clip-count {
    color: inherit;
  }
  .selection-clip-btn:hover:enabled,
  .selection-clip-btn:focus-visible {
    color: var(--primary);
    background: var(--bg-subtle);
    outline: none;
  }
  .selection-clip-btn:disabled {
    cursor: not-allowed;
    opacity: 0.4;
  }

  .selection-grip {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-md);
    height: var(--space-lg);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: grab;
    touch-action: none;
  }
  .selection-grip.is-dragging {
    color: var(--primary);
    cursor: grabbing;
  }
  .selection-grip:hover,
  .selection-grip:focus-visible {
    color: var(--text-bright);
    outline: none;
  }
  .selection-grip svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: currentColor;
  }

  .selection-icon {
    display: grid;
    flex: none;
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
  .selection-icon:hover:enabled,
  .selection-icon:focus-visible {
    color: var(--text-bright);
    border-color: var(--border-light);
    outline: none;
  }
  .selection-icon:disabled {
    cursor: not-allowed;
    opacity: 0.4;
  }
  /* Short windows: the photo bar above went to one line, this row gives back
     a few pixels too. The top keeps 2px more than the bottom: the resize line
     just above it reads as part of the gap. */
  @media (max-height: 960px) {
    .selection-bar:not(.side) {
      margin-top: var(--space-3xs);
      padding-block: calc(var(--space-2xs) + 2px) var(--space-2xs);
    }
  }
</style>
