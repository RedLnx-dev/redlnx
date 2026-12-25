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
  // The per-view half of the search: what the header's one field found here
  // (jump-to suggestions), where you are and what the parser understood. The
  // field, the order menu and the filters live in the library header; this
  // view hands the header its order menu.
  import Button from '../atoms/Button.svelte';
  import LibrarySearchJumpTo from './LibrarySearchJumpTo.svelte';
  import { t } from '../lib/library-bridge.js';
  import {
    applyComposedFilter,
    libraryFilter,
    hasActiveQuery,
    mergedFacets,
    resetLibraryQuery,
  } from '../lib/library/library-filter.svelte.js';
  import { filterDrawer, toggleFilterDrawer } from '../lib/library/filter-drawer.svelte.js';
  import { libraryView } from '../lib/library/library-view.svelte.js';
  import { libraryChrome } from '../lib/library/library-chrome.svelte.js';
  import { publishHeader } from '../lib/library/library-header.svelte.js';
  import { collectionBrowse, ensureCollections } from '../lib/library/library-browse.svelte.js';
  import { formatRatingFilter } from '../lib/library/library-grading.js';

  let {
    view = 'grid',
    sort = null,
    browseSortable = true,
    collections = [],
    folders = [],
    keywords = [],
    colorLabel = null,
  } = $props();

  $effect(() => {
    publishHeader(view, { sort, browseSortable });
  });

  const COLOR_NAMES = { 1: 'red', 2: 'yellow', 3: 'green', 4: 'blue', 5: 'purple', 6: 'custom' };

  function isNavigationContext() {
    const facets = libraryFilter.facets || {};
    const locationCount = Number(Boolean(facets.folder)) + Number(Boolean(facets.collection_id));
    return (
      libraryFilter.kind === 'query' &&
      !libraryFilter.text.trim() &&
      Object.keys(libraryFilter.quick).length === 0 &&
      Object.keys(facets).length === 1 &&
      locationCount === 1
    );
  }

  function collectionName(id) {
    if (!id) return '';
    const found = (collectionBrowse.data || []).find((card) => String(card.id) === String(id));
    return found?.name || '';
  }

  $effect(() => {
    const id = libraryFilter.facets?.collection_id;
    if (id && !collectionName(id)) ensureCollections();
  });

  const navigationContext = $derived(isNavigationContext());
  const navigationKind = $derived(libraryFilter.facets?.collection_id ? 'Collection' : 'Folder');
  const navigationLabel = $derived(
    libraryFilter.label ||
      collectionName(libraryFilter.facets?.collection_id) ||
      pathTail(libraryFilter.facets?.folder || ''),
  );
  const compact = $derived(
    libraryChrome.scrolled || (hasActiveQuery() && !navigationContext) || libraryView.mode !== 'grid',
  );
  const browseKind = $derived(view === 'folders' || view === 'collections');
  // What narrows the photos shown: the filters set in the drawer and the dock,
  // and what the parser read in the search text.
  const applied = $derived(mergedFacets() || {});
  const contextChips = $derived.by(() => {
    const parsedFacets = { ...(libraryFilter.parsed?.facets || {}) };
    if (applied.rating_min != null || applied.rating_max != null) {
      delete parsedFacets.rating_min;
      delete parsedFacets.rating_max;
    }
    return facetChips({
      facets: { ...parsedFacets, ...applied },
      keyword_boost: libraryFilter.parsed?.keyword_boost,
    }).filter((chip) => !(browseKind && chip.location));
  });
  // A condition read in the text leaves with the text, not from here.
  const removable = (chip) => chip.keys.some((key) => applied[key] != null);
  const clearable = $derived(contextChips.some((chip) => !chip.location && removable(chip)));

  function applyFacets(facets) {
    applyComposedFilter(libraryFilter.text, Object.keys(facets).length ? facets : null, libraryFilter.label, { keepQuick: true });
    // An open filter panel is rebuilt on what is left.
    filterDrawer.revision += 1;
  }

  function dropFacets(keys) {
    const facets = { ...(libraryFilter.facets || {}) };
    const quick = { ...libraryFilter.quick };
    for (const key of keys) {
      delete facets[key];
      delete quick[key];
    }
    libraryFilter.quick = quick;
    applyFacets(facets);
  }

  // One excluded condition leaves; the others of its group stay.
  function dropExcluded(index) {
    const facets = { ...(libraryFilter.facets || {}) };
    const rest = (facets.none || []).filter((_, at) => at !== index);
    if (rest.length) facets.none = rest;
    else delete facets.none;
    applyFacets(facets);
  }

  function dropChip(chip) {
    if (chip.excluded != null) dropExcluded(chip.excluded);
    else dropFacets(chip.keys);
  }

  function clearFilters() {
    dropFacets(contextChips.filter((chip) => !chip.location).flatMap((chip) => chip.keys));
  }

  function pathTail(path) {
    const parts = String(path)
      .split(/[\\/]/)
      .filter(Boolean);
    return parts[parts.length - 1] || String(path);
  }

  function facetChips(ir) {
    const facets = ir?.facets;
    if (!facets) return [];
    const chips = [];
    const push = (text, ...keys) => chips.push({ key: text, text, keys, location: false });
    // A range reads as one condition: both ends, or the end that is set.
    const range = (lo, hi, name, loKey, hiKey) => {
      if (lo != null && hi != null) push(lo === hi ? name(lo) : name(`${lo}–${hi}`), loKey, hiKey);
      else if (lo != null) push(t('catalog.chipAndUp', { what: name(lo) }), loKey);
      else if (hi != null) push(t('catalog.chipUpTo', { what: name(hi) }), hiKey);
    };
    if (facets.make) push(facets.make, 'make');
    if (facets.model) push(facets.model, 'model');
    if (facets.lens) push(facets.lens, 'lens');
    range(facets.focal_min, facets.focal_max, (value) => `${value} mm`, 'focal_min', 'focal_max');
    range(facets.iso_min, facets.iso_max, (value) => `ISO ${value}`, 'iso_min', 'iso_max');
    // An aperture typed in the search is a narrow range round the stop; the
    // panel's from / to are bounds, and one alone is not a stop.
    const { aperture_min: wide, aperture_max: narrow } = facets;
    if (wide != null && narrow != null && narrow - wide < 0.2) {
      push(`f/${((wide + narrow) / 2).toFixed(1)}`, 'aperture_min', 'aperture_max');
    } else range(wide, narrow, (value) => `f/${value}`, 'aperture_min', 'aperture_max');
    if (facets.capture_from || facets.capture_to) {
      const from = String(facets.capture_from || '…').slice(0, 10);
      // The end is the first instant left out: the last day shown is the one before.
      const end = Date.parse(facets.capture_to || '');
      const to = Number.isFinite(end) ? new Date(end - 1).toISOString().slice(0, 10) : '…';
      push(`${from} – ${to}`, 'capture_from', 'capture_to');
    }
    if (facets.captured_within) {
      const { amount, unit } = facets.captured_within;
      const unitKey = `catalog.filtersUnit${unit.charAt(0).toUpperCase()}${unit.slice(1)}`;
      push(t('catalog.chipLast', { amount, unit: t(unitKey) }), 'captured_within');
    }
    if (facets.developed != null) push(t(facets.developed ? 'catalog.chipDeveloped' : 'catalog.chipNotDeveloped'), 'developed');
    // "Match any" is one condition, read as its alternatives; each excluded
    // condition stands, and leaves, alone.
    if (facets.any?.length) push(facets.any.map(ruleText).join(` ${t('catalog.chipOr')} `), 'any');
    (facets.none || []).forEach((rule, index) => {
      const text = t('catalog.chipNot', { what: ruleText(rule) });
      chips.push({ key: `none:${index}:${text}`, text, keys: ['none'], excluded: index, location: false });
    });
    if (facets.filename) push(`${t('catalog.filtersFilename')} ${facets.filename}`, 'filename');
    if (facets.creator) push(`${t('iptc.fields.creator')} ${facets.creator}`, 'creator');
    if (facets.city) push(`${t('iptc.fields.city')} ${facets.city}`, 'city');
    if (facets.caption) push(`${t('iptc.fields.caption')} ${facets.caption}`, 'caption');
    if (facets.copyright) push(`${t('iptc.fields.copyright')} ${facets.copyright}`, 'copyright');
    if (facets.rating_min != null || facets.rating_max != null) {
      push(formatRatingFilter(facets, t), 'rating_min', 'rating_max');
    }
    if (facets.pick === false && facets.reject === false) push(t('catalog.filtersFlagUnflagged'), 'pick', 'reject');
    else {
      const flag = (value, labelKey, key) => {
        if (value != null) push(value ? t(labelKey) : t('catalog.chipNot', { what: t(labelKey) }), key);
      };
      flag(facets.pick, 'catalog.filtersFlagPicked', 'pick');
      flag(facets.reject, 'catalog.filtersFlagRejected', 'reject');
    }
    if (facets.color_label != null) {
      push(t('catalog.quickColor', { name: COLOR_NAMES[facets.color_label] ?? facets.color_label }), 'color_label');
    }
    if (facets.keyword) push(`${t('catalog.filtersKeyword')} ${facets.keyword}`, 'keyword');
    // An implicit keyword match ranks its photos first without filtering.
    else if (ir.keyword_boost) push(t('catalog.chipKeywordFirst', { name: ir.keyword_boost }));
    if (facets.folder) {
      chips.push({
        key: 'folder',
        text: `${t('catalog.searchLocationFolder')} ${pathTail(facets.folder)}`,
        keys: ['folder'],
        location: true,
      });
    }
    if (facets.collection_id) {
      const name = libraryFilter.label || collectionName(facets.collection_id);
      chips.push({
        key: 'collection',
        text: `${t('catalog.searchLocationCollection')} ${name}`.trim(),
        keys: ['collection_id'],
        location: true,
      });
    }
    return chips;
  }

  // One rule of a "match any" or "exclude" group, as its chip would read.
  function ruleText(rule) {
    return facetChips({ facets: rule }).map((chip) => chip.text).join(', ');
  }
</script>

<div class="lib-search" class:compact>
  <LibrarySearchJumpTo query={libraryFilter.text} {collections} {folders} {keywords} {colorLabel} {compact} />

  <!-- Free text needs no echo under the field it was typed in, and saving a
       query lives in the filter drawer. What stays is where you are (a
       location you navigated to) and what the parser understood. -->
  {#if navigationContext && !browseKind}
    <nav class="lib-search-context" aria-label={t('catalog.searchContext')}>
      <Button
        variant="ghost"
        size="sm"
        aria-label={t('catalog.searchBack')}
        onclick={resetLibraryQuery}
      >
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <path d="M10 3 5 8l5 5" fill="none" stroke="currentColor" stroke-width="1.5" />
        </svg>
      </Button>
      <span class="lib-search-context-kind">{t(`catalog.searchLocation${navigationKind}`)}</span>
      <strong class="lib-search-context-name">{navigationLabel}</strong>
    </nav>
  {:else if contextChips.length}
    <div class="lib-search-understood" role="group" aria-label={t('catalog.searchContext')}>
      <button type="button" class="lib-search-filters" aria-controls="lib-filter-drawer" onclick={() => toggleFilterDrawer(true)}>
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <path d="M2 3h12L9.5 8.5V13l-3 1.5V8.5z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" />
        </svg>
        {t('catalog.filtersOpen')}
      </button>
      {#each contextChips as chip (chip.key)}
        <span class="lib-search-chip">
          {chip.text}
          {#if removable(chip)}
            <button type="button" aria-label={`${t('catalog.filtersClear')} ${chip.text}`} onclick={() => dropChip(chip)}>
              <svg viewBox="0 0 16 16" width="9" height="9" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" /></svg>
            </button>
          {/if}
        </span>
      {/each}
      {#if clearable}
        <button type="button" class="lib-search-clear" onclick={clearFilters}>{t('catalog.filtersClear')}</button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .lib-search {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2xs);
    padding: 0 var(--space-2xs);
  }

  .lib-search:empty {
    display: none;
  }

  /* The grid is narrowed: said where the photos are, each condition by name. */
  .lib-search-understood {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: var(--space-2xs);
    width: 100%;
    max-width: 64rem;
    padding-top: var(--space-2xs);
  }

  .lib-search-filters,
  .lib-search-clear {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-lg);
    padding: 0 var(--space-2xs);
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    cursor: pointer;
  }

  .lib-search-filters:hover,
  .lib-search-clear:hover {
    color: var(--text-bright);
  }

  .lib-search-chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-lg);
    padding: 0 var(--space-xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    color: var(--text-bright);
    font: 500 var(--fs-xs) / 1 var(--mono);
  }

  .lib-search-chip button {
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .lib-search-chip button:hover {
    color: var(--text-bright);
  }

  .lib-search-context {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    width: min(100%, 52rem);
    padding: var(--space-2xs) var(--space-3xs) 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .lib-search-context-kind {
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .lib-search-context-name {
    overflow: hidden;
    color: var(--text);
    font: 600 var(--fs-xs) / 1 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
