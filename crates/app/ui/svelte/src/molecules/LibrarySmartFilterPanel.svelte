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

<script module>
  // The conditions this panel edits, grouped the way one rule of an
  // any/none group carries them (a range or the flag pair is one rule).
  const RULES = [
    ['make'], ['model'], ['lens'], ['keyword'], ['source_id'], ['rating_min', 'rating_max'], ['pick', 'reject'],
    ['color_label'], ['iso_min', 'iso_max'], ['aperture_min', 'aperture_max'],
    ['focal_min', 'focal_max'], ['capture_from', 'capture_to'], ['captured_within'], ['developed'],
    ['creator'], ['city'], ['caption'], ['copyright'],
    ['folder'], ['collection_id'], ['filename'],
  ];
  const PANEL_KEYS = new Set(RULES.flat());
  // Anything else in the active filter (the scope a click narrowed it to) is
  // carried through untouched when the panel applies.
  const SMART_FILTER_KEYS = new Set([...PANEL_KEYS, 'any', 'none']);

  // How many conditions a filter holds: a range or the flag pair is one, and
  // so is each rule of an any/none group.
  export function countConditions(facets) {
    if (!facets) return 0;
    const plain = RULES.filter((keys) => keys.some((key) => facets[key] != null)).length;
    return plain + (facets.any?.length || 0) + (facets.none?.length || 0);
  }
</script>

<script>
  import { untrack } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import SearchableCombobox from './SearchableCombobox.svelte';
  import {
    t,
    showToast,
    libraryCatalogSources,
    libraryFacetVocab,
    librarySmartSave,
    librarySmartUpdate,
  } from '../lib/library-bridge.js';
  import {
    applyComposedFilter,
    bumpLibraryData,
    libraryFilter,
    mergedFacets,
  } from '../lib/library/library-filter.svelte.js';
  import { endSmartRulesEdit, smartRulesEdit } from '../lib/library/smart-rules-edit.svelte.js';
  import {
    collectionTreeBrowse,
    ensureCollectionTree,
    ensureFolders,
    folderBrowse,
  } from '../lib/library/library-browse.svelte.js';
  import {
    GRADING_COLORS,
    RATING_OPS,
    formatRatingFilter,
    ratingFacetsFor,
    ratingOpOf,
    ratingValueOf,
  } from '../lib/library/library-grading.js';
  import { coreStore } from '../lib/store-bridge.js';
  import { userMessage } from '../../shared/user-error.js';

  let { onclose } = $props();

  const COLORS = GRADING_COLORS.filter((color) => color.value > 0);
  const FLAGS = [
    { key: 'picked', labelKey: 'catalog.filtersFlagPicked' },
    { key: 'rejected', labelKey: 'catalog.filtersFlagRejected' },
    { key: 'unflagged', labelKey: 'catalog.filtersFlagUnflagged' },
  ];

  let vocab = $state(null);
  let sources = $state([]);
  let vocabFailed = $state(false);
  let make = $state('');
  let model = $state('');
  let lens = $state('');
  let keyword = $state('');
  let sourceId = $state('');
  let ratingOp = $state('gte');
  let ratingValue = $state(null);
  let flagMode = $state('any');
  let colorLabel = $state(0);
  let isoMin = $state('');
  let isoMax = $state('');
  let apertureMin = $state('');
  let apertureMax = $state('');
  let focalMin = $state('');
  let focalMax = $state('');
  let dateFrom = $state('');
  let dateTo = $state('');
  let withinAmount = $state('');
  let withinUnit = $state('days');
  let developMode = $state('any');
  let creator = $state('');
  let city = $state('');
  let caption = $state('');
  let copyright = $state('');
  let folder = $state('');
  let collectionId = $state('');
  let filename = $state('');
  let saveOpen = $state(false);
  let saveName = $state('');
  let saveError = $state('');

  const MATCH_MODES = [
    { key: 'all', labelKey: 'catalog.filtersMatchAll' },
    { key: 'any', labelKey: 'catalog.filtersMatchAny' },
    { key: 'none', labelKey: 'catalog.filtersMatchNone' },
  ];
  const DEVELOP_MODES = [
    { key: 'developed', labelKey: 'catalog.filtersFlagYes' },
    { key: 'undeveloped', labelKey: 'catalog.filtersFlagNo' },
  ];
  const UNIT_LABELS = {
    days: 'catalog.filtersUnitDays',
    weeks: 'catalog.filtersUnitWeeks',
    months: 'catalog.filtersUnitMonths',
    years: 'catalog.filtersUnitYears',
  };
  const SPAN_UNITS = Object.keys(UNIT_LABELS);

  // Open on the active filter: an empty form would clear it on apply. Groups
  // the form cannot show are carried through unchanged.
  // A saved query spells every unset facet as null.
  const defined = (facets) =>
    Object.fromEntries(Object.entries(facets || {}).filter(([, value]) => value !== null && value !== undefined));
  const initial = untrack(() => defined(libraryFilter.facets));
  const plainRules = Object.keys(initial).some((key) => PANEL_KEYS.has(key));
  const startMode = (
    !plainRules && initial.any?.length && !initial.none?.length ? 'any'
      : !plainRules && initial.none?.length && !initial.any?.length ? 'none'
        : 'all'
  );
  let matchMode = $state(startMode);
  const carriedGroups = Object.fromEntries(
    ['any', 'none'].filter((key) => key !== startMode && initial[key]?.length).map((key) => [key, initial[key]]),
  );
  const startFacets = {
    ...initial,
    ...Object.assign({}, ...(startMode === 'all' ? [] : initial[startMode].map(defined))),
  };
  const fromIsoDay = (value, addDays = 0) => {
    const stamp = Date.parse(value || '');
    return Number.isFinite(stamp) ? new Date(stamp + addDays * 86400000).toISOString().slice(0, 10) : '';
  };
  make = startFacets.make || '';
  model = startFacets.model || '';
  lens = startFacets.lens || '';
  keyword = startFacets.keyword || '';
  sourceId = startFacets.source_id || '';
  ratingOp = ratingOpOf(startFacets);
  ratingValue = ratingValueOf(startFacets);
  flagMode = startFacets.pick === true ? 'picked'
    : startFacets.reject === true ? 'rejected'
      : startFacets.pick === false && startFacets.reject === false ? 'unflagged'
        : 'any';
  colorLabel = Number(startFacets.color_label) || 0;
  isoMin = startFacets.iso_min ?? '';
  isoMax = startFacets.iso_max ?? '';
  apertureMin = startFacets.aperture_min ?? '';
  apertureMax = startFacets.aperture_max ?? '';
  focalMin = startFacets.focal_min ?? '';
  focalMax = startFacets.focal_max ?? '';
  dateFrom = fromIsoDay(startFacets.capture_from);
  dateTo = fromIsoDay(startFacets.capture_to, -1);
  withinAmount = startFacets.captured_within?.amount ?? '';
  withinUnit = SPAN_UNITS.includes(startFacets.captured_within?.unit) ? startFacets.captured_within.unit : 'days';
  developMode = startFacets.developed === true ? 'developed' : startFacets.developed === false ? 'undeveloped' : 'any';
  creator = startFacets.creator || '';
  city = startFacets.city || '';
  caption = startFacets.caption || '';
  copyright = startFacets.copyright || '';
  folder = startFacets.folder || '';
  collectionId = startFacets.collection_id || '';
  filename = startFacets.filename || '';

  // The drawer stays open across sections; the panel stays mounted (a rules
  // edit lives in it) but follows the library only while Collection is shown.
  const shown = $derived($coreStore.currentSection === 'catalog');
  $effect(() => {
    if (!shown) return;
    ensureFolders();
    ensureCollectionTree();
  });

  $effect(() => {
    let active = true;
    libraryFacetVocab()
      .then((loaded) => {
        if (!active) return;
        vocab = loaded;
        vocabFailed = false;
      })
      .catch((failure) => {
        if (!active) return;
        console.warn('[library] filter vocabularies unavailable', failure);
        vocabFailed = true;
      });
    libraryCatalogSources()
      .then((loadedSources) => {
        if (active) sources = loadedSources || [];
      })
      .catch((failure) => {
        console.warn('[library] catalog sources unavailable', failure);
      });
    return () => {
      active = false;
    };
  });

  // "Any" heads every list: it is how a picked value is let go again.
  const vocabOptions = (values) => [
    { value: '', label: t('catalog.filtersAny'), group: null },
    ...(values || []).map((value) => ({ value, label: value, group: null })),
  ];
  const makeOptions = $derived(vocabOptions(vocab?.makes));
  const modelOptions = $derived(vocabOptions(vocab?.models));
  const lensOptions = $derived(vocabOptions(vocab?.lenses));
  const keywordOptions = $derived(vocabOptions(vocab?.keywords));
  const sourceOptions = $derived([
    { value: '', label: t('catalog.filtersAny'), group: null },
    ...sources.map((source) => ({
      value: source.id,
      label: source.label,
      group: null,
      meta:
        source.id.slice(0, 8) +
        (source.conflict_count > 0 ? `, ${t('catalog.sourceConflicts', { count: source.conflict_count })}` : ''),
    })),
  ]);

  const num = (value) => {
    const parsed = Number.parseFloat(String(value).trim());
    return Number.isFinite(parsed) ? parsed : null;
  };

  function isoDay(value, addDays = 0) {
    if (!value) return null;
    const stamp = Date.parse(`${value}T00:00:00Z`);
    if (!Number.isFinite(stamp)) return null;
    return new Date(stamp + addDays * 86400000).toISOString();
  }

  function ownFacets() {
    const ratingBounds = ratingValue != null
      ? ratingFacetsFor(ratingOp, ratingValue)
      : { rating_min: null, rating_max: null };
    const facets = {
      make: make || null,
      model: model || null,
      lens: lens || null,
      keyword: keyword || null,
      source_id: sourceId || null,
      rating_min: ratingBounds.rating_min,
      rating_max: ratingBounds.rating_max,
      pick: flagMode === 'picked' ? true : flagMode === 'unflagged' ? false : null,
      reject: flagMode === 'rejected' ? true : flagMode === 'unflagged' ? false : null,
      color_label: colorLabel > 0 ? colorLabel : null,
      iso_min: num(isoMin),
      iso_max: num(isoMax),
      aperture_min: num(apertureMin),
      aperture_max: num(apertureMax),
      focal_min: num(focalMin),
      focal_max: num(focalMax),
      capture_from: isoDay(dateFrom),
      capture_to: isoDay(dateTo, 1),
      captured_within: num(withinAmount) > 0 ? { amount: Math.round(num(withinAmount)), unit: withinUnit } : null,
      developed: developMode === 'developed' ? true : developMode === 'undeveloped' ? false : null,
      creator: creator.trim() || null,
      city: city.trim() || null,
      caption: caption.trim() || null,
      copyright: copyright.trim() || null,
      folder: folder || null,
      collection_id: collectionId || null,
      filename: filename.trim() || null,
    };
    for (const key of Object.keys(facets)) {
      if (facets[key] === null) delete facets[key];
    }
    return facets;
  }

  // "Any" and "none" turn each rule into one entry of that group.
  function composeFacets() {
    const own = ownFacets();
    const facets = { ...carriedGroups };
    if (matchMode === 'all') {
      Object.assign(facets, own);
    } else {
      const entries = RULES.map((keys) =>
        Object.fromEntries(keys.filter((key) => key in own).map((key) => [key, own[key]])),
      ).filter((entry) => Object.keys(entry).length);
      if (entries.length) facets[matchMode] = entries;
    }
    // Keep the scope the filter was already narrowed to.
    for (const [key, value] of Object.entries(libraryFilter.facets || {})) {
      if (!SMART_FILTER_KEYS.has(key)) facets[key] = value;
    }
    return Object.keys(facets).length ? facets : null;
  }

  const folderOptions = $derived.by(() => {
    const options = [{ value: '', label: t('catalog.filtersAny'), group: null }];
    const visit = (nodes) => {
      for (const node of nodes || []) {
        if (node.path) options.push({ value: node.path, label: node.path, group: null });
        visit(node.children);
      }
    };
    visit(folderBrowse.data);
    return options;
  });
  const collectionOptions = $derived([
    { value: '', label: t('catalog.filtersAny'), group: null },
    // A smart collection resolves only as the whole scope, not inside a group.
    ...collectionTreeBrowse.data
      .filter((row) => row.kind !== 'smart')
      .map((row) => ({ value: row.id, label: row.name, group: null }))
      .sort((a, b) => a.label.localeCompare(b.label)),
  ]);
  const unitOptions = $derived(
    SPAN_UNITS.map((unit) => ({ value: unit, label: t(UNIT_LABELS[unit]), group: null })),
  );

  const activeCount = $derived(countConditions(ownFacets()));

  // Every change applies, typing after a settle. The search text belongs to
  // the search bar; the panel carries it through.
  const TYPING_SETTLE_MS = 300;
  let lastApplied = untrack(() => JSON.stringify(libraryFilter.facets || null));
  $effect(() => {
    const facets = composeFacets();
    const key = JSON.stringify(facets || null);
    if (key === lastApplied) return;
    const timer = setTimeout(() => {
      lastApplied = key;
      applyComposedFilter(untrack(() => libraryFilter.text || ''), facets, '', { keepQuick: true });
    }, TYPING_SETTLE_MS);
    return () => clearTimeout(timer);
  });

  // The search text is edited here too: the scrim covers the header's field
  // while the drawer is open. It searches on Enter, as the header does.
  let searchDraft = $state('');
  $effect(() => {
    searchDraft = libraryFilter.text || '';
  });

  function applySearchDraft(text) {
    searchDraft = text;
    applyComposedFilter(text.trim(), libraryFilter.facets, '', { keepQuick: true });
  }

  function clearAll() {
    make = '';
    model = '';
    lens = '';
    keyword = '';
    sourceId = '';
    ratingOp = 'gte';
    ratingValue = null;
    flagMode = 'any';
    colorLabel = 0;
    isoMin = '';
    isoMax = '';
    apertureMin = '';
    apertureMax = '';
    focalMin = '';
    focalMax = '';
    dateFrom = '';
    dateTo = '';
    withinAmount = '';
    developMode = 'any';
    creator = '';
    city = '';
    caption = '';
    copyright = '';
    folder = '';
    collectionId = '';
    filename = '';
  }

  const currentIr = () => {
    const panelFacets = composeFacets() || {};
    const text = (libraryFilter.text || '').trim();
    // What the search text was read as is a rule too. The other facets of the
    // query that ran are the filters it ran under: the panel's own are above,
    // the quick ones and the workspace are no rule of the collection.
    const parsed = text ? libraryFilter.parsed : null;
    const asked = { ...mergedFacets(), workspace_id: true };
    const read = Object.entries(defined(parsed?.facets ?? {})).filter(([key]) => !(key in asked));
    const ir = {
      ir_version: 1,
      facets: { ...Object.fromEntries(read), ...panelFacets },
      residual_text: parsed ? (parsed.residual_text || '').trim() : text,
      limit: 60,
    };
    if (parsed?.name_word && !panelFacets.filename) ir.name_word = parsed.name_word;
    return ir;
  };

  async function save(event) {
    event.preventDefault();
    const name = saveName.trim();
    if (!name) return;
    saveError = '';
    try {
      const saved = await librarySmartSave(name, currentIr());
      bumpLibraryData({ folders: false });
      showToast(t('catalog.filtersSaved', { name: saved.name }), 'success');
      saveName = '';
      saveOpen = false;
    } catch (failure) {
      saveError = userMessage(failure, t('catalog.filtersSaveFailed'), 'smart-save');
    }
  }

  // Leaving the drawer ends the rules edit it was opened for: the next
  // opening is a plain filter.
  const editingId = untrack(() => smartRulesEdit.id);
  $effect(() => () => {
    if (editingId && smartRulesEdit.id === editingId) endSmartRulesEdit();
  });

  async function saveRules() {
    saveError = '';
    try {
      await librarySmartUpdate(smartRulesEdit.id, currentIr());
      bumpLibraryData({ folders: false });
      showToast(t('catalog.smartRulesSaved', { name: smartRulesEdit.name }), 'success');
      onclose?.();
    } catch (failure) {
      saveError = userMessage(failure, t('catalog.filtersSaveFailed'), 'smart-save');
    }
  }

  // Groups fold; which are open is remembered, and a folded group with a
  // condition on shows a dot so nothing filters out of sight.
  const GROUPS_KEY = 'redlnx.library.filterGroups';
  let openGroups = $state(
    (() => {
      try {
        const stored = JSON.parse(localStorage.getItem(GROUPS_KEY));
        if (Array.isArray(stored)) return stored;
      } catch (_) { /* first run opens the defaults */ }
      return ['grading', 'camera'];
    })(),
  );
  function toggleGroup(key) {
    openGroups = openGroups.includes(key) ? openGroups.filter((group) => group !== key) : [...openGroups, key];
    try {
      localStorage.setItem(GROUPS_KEY, JSON.stringify(openGroups));
    } catch (_) { /* storage is a convenience */ }
  }
  const groupActive = $derived({
    grading: ratingValue != null || flagMode !== 'any' || colorLabel > 0 || developMode !== 'any',
    camera: Boolean(make || model || lens || sourceId),
    exposure: [isoMin, isoMax, apertureMin, apertureMax, focalMin, focalMax].some((value) => String(value).trim() !== ''),
    date: Boolean(dateFrom || dateTo || num(withinAmount) > 0),
    keyword: Boolean(keyword),
    iptc: Boolean(creator.trim() || city.trim() || caption.trim() || copyright.trim()),
    place: Boolean(folder || collectionId || filename.trim()),
  });
</script>

{#snippet group(key, labelKey, body)}
  <section class="sf-group" class:open={openGroups.includes(key)}>
    <button type="button" class="sf-group-head" aria-expanded={openGroups.includes(key)} onclick={() => toggleGroup(key)}>
      <svg viewBox="0 0 8 8" width="8" height="8" aria-hidden="true"><path d="M2.5 1 5.5 4 2.5 7" fill="none" stroke="currentColor" stroke-width="1.3" /></svg>
      <span>{t(labelKey)}</span>
      {#if groupActive[key]}<span class="sf-dot" aria-hidden="true"></span>{/if}
    </button>
    {#if openGroups.includes(key)}
      <div class="sf-group-body">{@render body()}</div>
    {/if}
  </section>
{/snippet}

{#snippet combo(id, labelKey, options, value, onchange)}
  <div class="sf-row">
    <span class="sf-label">{t(labelKey)}</span>
    <SearchableCombobox
      {id}
      {options}
      {value}
      placeholder={t('catalog.filtersAny')}
      searchPlaceholder={t('catalog.filtersSearchPlaceholder')}
      emptyLabel={t('catalog.filtersNoMatches')}
      {onchange}
    />
  </div>
{/snippet}

{#snippet range(labelKey, step, lo, hi, setLo, setHi)}
  <div class="sf-row">
    <span class="sf-label">{t(labelKey)}</span>
    <span class="sf-range">
      <input type="number" {step} value={lo} placeholder={t('catalog.filtersFrom')} aria-label={`${t(labelKey)} ${t('catalog.filtersFrom')}`} oninput={(event) => setLo(event.currentTarget.value)} />
      <span aria-hidden="true">–</span>
      <input type="number" {step} value={hi} placeholder={t('catalog.filtersTo')} aria-label={`${t(labelKey)} ${t('catalog.filtersTo')}`} oninput={(event) => setHi(event.currentTarget.value)} />
    </span>
  </div>
{/snippet}

{#snippet grading()}
  <div class="sf-row">
    <span class="sf-label">{t('catalog.filtersRating')}</span>
    <span class="sf-rating">
      <span class="sf-segment sf-rating-op" role="group" aria-label={t('catalog.ratingOp')}>
        {#each RATING_OPS as op (op.key)}
          <button
            type="button"
            class:active={ratingOp === op.key}
            aria-pressed={ratingOp === op.key}
            title={t(op.labelKey)}
            aria-label={t(op.labelKey)}
            onclick={() => (ratingOp = op.key)}
          >{op.symbol}</button>
        {/each}
      </span>
      <span class="sf-stars" role="group" aria-label={t('catalog.filtersRating')}>
        {#each [1, 2, 3, 4, 5] as stars (stars)}
          <button
            type="button"
            class="sf-star"
            class:active={ratingValue != null && stars <= ratingValue}
            aria-label={formatRatingFilter(ratingFacetsFor(ratingOp, stars), t)}
            aria-pressed={ratingValue === stars}
            onclick={() => (ratingValue = ratingValue === stars ? null : stars)}
          >
            <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true">
              <path d="M12 2 14.4 8.8 21.5 8.9 15.8 13.2 17.9 20.1 12 16 6.1 20.1 8.2 13.2 2.5 8.9 9.6 8.8Z" fill="currentColor" />
            </svg>
          </button>
        {/each}
      </span>
    </span>
  </div>
  <div class="sf-row">
    <span class="sf-label">{t('catalog.filtersFlag')}</span>
    <span class="sf-segment" role="group" aria-label={t('catalog.filtersFlag')}>
      {#each FLAGS as flag (flag.key)}
        <button type="button" class:active={flagMode === flag.key} aria-pressed={flagMode === flag.key} title={t(flag.labelKey)} onclick={() => (flagMode = flagMode === flag.key ? 'any' : flag.key)}>
          {#if flag.key === 'picked'}
            <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true"><path d="M4 2v12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /><path d="M4 2.5 12 4.5 4 6.5Z" fill="currentColor" /></svg>
          {:else if flag.key === 'rejected'}
            <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true"><path d="M4 2v12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /><path d="M4 2.5 12 4.5 4 6.5Z" fill="currentColor" /><path d="M9 9l4 4M13 9l-4 4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" /></svg>
          {:else if flag.key === 'unflagged'}
            <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true"><path d="M4 2v12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /><path d="M4 2.5 12 4.5 4 6.5Z" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" /></svg>
          {/if}
          <span class="sf-sr">{t(flag.labelKey)}</span>
        </button>
      {/each}
    </span>
  </div>
  <div class="sf-row">
    <span class="sf-label">{t('catalog.filtersColor')}</span>
    <span class="sf-colors">
      {#each COLORS as color (color.value)}
        <button
          type="button"
          class="sf-color"
          class:active={colorLabel === color.value}
          style:background={color.token}
          aria-label={t('catalog.quickColor', { name: color.name })}
          aria-pressed={colorLabel === color.value}
          onclick={() => (colorLabel = colorLabel === color.value ? 0 : color.value)}
        ></button>
      {/each}
    </span>
  </div>
  <div class="sf-row">
    <span class="sf-label">{t('catalog.filtersDevelop')}</span>
    <span class="sf-segment" role="group" aria-label={t('catalog.filtersDevelop')}>
      {#each DEVELOP_MODES as mode (mode.key)}
        <button type="button" class:active={developMode === mode.key} aria-pressed={developMode === mode.key} onclick={() => (developMode = developMode === mode.key ? 'any' : mode.key)}>
          <span>{t(mode.labelKey)}</span>
        </button>
      {/each}
    </span>
  </div>
{/snippet}

{#snippet place()}
  {@render combo('smartfilter-folder', 'catalog.filtersFolder', folderOptions, folder, (picked) => (folder = picked))}
  {@render combo('smartfilter-collection', 'catalog.filtersCollection', collectionOptions, collectionId, (picked) => (collectionId = picked))}
  <div class="sf-row">
    <span class="sf-label">{t('catalog.filtersFilename')}</span>
    <input class="sf-date" type="text" bind:value={filename} aria-label={t('catalog.filtersFilename')} />
  </div>
{/snippet}

{#snippet camera()}
  {@render combo('smartfilter-make', 'catalog.filtersMake', makeOptions, make, (picked) => (make = picked))}
  {@render combo('smartfilter-model', 'catalog.filtersModel', modelOptions, model, (picked) => (model = picked))}
  {@render combo('smartfilter-lens', 'catalog.filtersLens', lensOptions, lens, (picked) => (lens = picked))}
  {#if sources.length > 1}
    {@render combo('smartfilter-source', 'catalog.filtersSource', sourceOptions, sourceId, (picked) => (sourceId = picked))}
  {/if}
{/snippet}

{#snippet exposure()}
  {@render range('catalog.filtersIso', '1', isoMin, isoMax, (value) => (isoMin = value), (value) => (isoMax = value))}
  {@render range('catalog.filtersAperture', '0.1', apertureMin, apertureMax, (value) => (apertureMin = value), (value) => (apertureMax = value))}
  {@render range('catalog.filtersFocal', '1', focalMin, focalMax, (value) => (focalMin = value), (value) => (focalMax = value))}
{/snippet}

{#snippet dates()}
  <div class="sf-row">
    <span class="sf-label">{t('catalog.filtersFrom')}</span>
    <input class="sf-date" type="date" bind:value={dateFrom} aria-label={`${t('catalog.filtersDate')} ${t('catalog.filtersFrom')}`} />
  </div>
  <div class="sf-row">
    <span class="sf-label">{t('catalog.filtersTo')}</span>
    <input class="sf-date" type="date" bind:value={dateTo} aria-label={`${t('catalog.filtersDate')} ${t('catalog.filtersTo')}`} />
  </div>
  <div class="sf-row">
    <span class="sf-label">{t('catalog.filtersWithin')}</span>
    <span class="sf-range sf-within">
      <input type="number" min="1" step="1" bind:value={withinAmount} aria-label={t('catalog.filtersWithin')} />
      <SearchableCombobox
        id="smartfilter-within-unit"
        options={unitOptions}
        value={withinUnit}
        searchPlaceholder={t('catalog.filtersSearchPlaceholder')}
        emptyLabel={t('catalog.filtersNoMatches')}
        onchange={(picked) => (withinUnit = picked || 'days')}
      />
    </span>
  </div>
{/snippet}

{#snippet keywords()}
  {@render combo('smartfilter-keyword', 'catalog.filtersKeyword', keywordOptions, keyword, (picked) => (keyword = picked))}
{/snippet}

{#snippet iptc()}
  <div class="sf-row">
    <span class="sf-label">{t('iptc.fields.creator')}</span>
    <input class="sf-date" type="text" bind:value={creator} aria-label={t('iptc.fields.creator')} />
  </div>
  <div class="sf-row">
    <span class="sf-label">{t('iptc.fields.city')}</span>
    <input class="sf-date" type="text" bind:value={city} aria-label={t('iptc.fields.city')} />
  </div>
  <div class="sf-row">
    <span class="sf-label">{t('iptc.fields.caption')}</span>
    <input class="sf-date" type="text" bind:value={caption} aria-label={t('iptc.fields.caption')} />
  </div>
  <div class="sf-row">
    <span class="sf-label">{t('iptc.fields.copyright')}</span>
    <input class="sf-date" type="text" bind:value={copyright} aria-label={t('iptc.fields.copyright')} />
  </div>
{/snippet}

<div class="sf">
  <div class="sf-head">
    <span class="sf-title">{t('catalog.filtersOpen')}</span>
    {#if activeCount}<span class="sf-count">{activeCount}</span>{/if}
    <span class="sf-gap"></span>
    {#if activeCount}
      <button type="button" class="sf-link" onclick={clearAll}>{t('catalog.filtersClear')}</button>
    {/if}
    <CloseButton label={t('common.close')} onclick={() => onclose?.()} />
  </div>

  <form class="sf-search" onsubmit={(event) => { event.preventDefault(); applySearchDraft(searchDraft); }}>
    <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true"><circle cx="7" cy="7" r="4.5" fill="none" stroke="currentColor" stroke-width="1.5" /><path d="M10.5 10.5 14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" /></svg>
    <input type="text" bind:value={searchDraft} placeholder={t('catalog.searchAction')} aria-label={t('catalog.searchAction')} />
    {#if searchDraft}
      <button type="button" class="sf-chip-clear" aria-label={t('catalog.filtersClearSearch')} onclick={() => applySearchDraft('')}>
        <svg viewBox="0 0 16 16" width="10" height="10" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
      </button>
    {/if}
  </form>

  {#if vocabFailed}
    <p class="sf-note">{t('catalog.filtersVocabUnavailable')}</p>
  {/if}

  <div class="sf-match">
    <span class="sf-segment" role="radiogroup" aria-label={t('catalog.filtersMatch')}>
      {#each MATCH_MODES as mode (mode.key)}
        <button type="button" role="radio" class:active={matchMode === mode.key} aria-checked={matchMode === mode.key} onclick={() => (matchMode = mode.key)}>
          <span>{t(mode.labelKey)}</span>
        </button>
      {/each}
    </span>
  </div>

  <div class="sf-groups">
    {@render group('grading', 'catalog.filtersGroupGrading', grading)}
    {@render group('camera', 'catalog.filtersGroupCamera', camera)}
    {@render group('exposure', 'catalog.filtersGroupExposure', exposure)}
    {@render group('date', 'catalog.filtersDate', dates)}
    {@render group('keyword', 'catalog.filtersKeyword', keywords)}
    {@render group('iptc', 'catalog.filtersGroupIptc', iptc)}
    {@render group('place', 'catalog.filtersGroupPlace', place)}
  </div>

  <div class="sf-foot">
    {#if smartRulesEdit.id}
      <Button variant="primary" size="sm" block onclick={saveRules}>
        {t('catalog.smartSaveRules', { name: smartRulesEdit.name })}
      </Button>
      {#if saveError}<p class="sf-note is-error">{saveError}</p>{/if}
    {:else if saveOpen}
      <form class="sf-save" onsubmit={save}>
        <input type="text" bind:value={saveName} placeholder={t('catalog.querySaveName')} aria-label={t('catalog.querySaveName')} />
        <Button variant="primary" size="sm" type="submit" disabled={!saveName.trim()}>{t('catalog.querySaveConfirm')}</Button>
        <Button variant="ghost" size="sm" onclick={() => { saveOpen = false; saveError = ''; }}>{t('common.cancel')}</Button>
      </form>
      {#if saveError}<p class="sf-note is-error">{saveError}</p>{/if}
    {:else}
      <Button variant="secondary" size="sm" block disabled={!activeCount && !libraryFilter.text?.trim()} onclick={() => (saveOpen = true)}>
        {t('catalog.filtersSaveSmart')}
      </Button>
    {/if}
  </div>
</div>

<style>
  .sf {
    display: flex;
    flex-direction: column;
    min-height: 100%;
  }

  .sf-head {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-xs) var(--space-sm);
    border-bottom: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  .sf-title {
    color: var(--text);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  .sf-count {
    display: grid;
    place-items: center;
    min-width: var(--space-md);
    height: var(--space-md);
    border-radius: var(--radius-pill);
    background: var(--primary);
    color: var(--primary-contrast);
    font: 700 var(--fs-2xs) / 1 var(--mono);
  }

  .sf-gap {
    flex: 1 1 auto;
  }

  .sf-link {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
    cursor: pointer;
  }

  .sf-link:hover,
  .sf-link:focus-visible {
    color: var(--primary);
    outline: none;
  }

  .sf-search {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    margin: var(--space-xs) var(--space-sm) 0;
    padding: 0 var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text-muted);
  }

  .sf-search:focus-within {
    border-color: var(--border-light);
  }

  .sf-search input {
    flex: 1 1 auto;
    min-width: 0;
    min-height: var(--space-lg);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text);
    font-size: var(--fs-xs);
    outline: none;
  }

  .sf-chip-clear {
    display: grid;
    place-items: center;
    padding: var(--space-3xs);
    border: 0;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .sf-chip-clear:hover {
    color: var(--text-bright);
  }

  .sf-note {
    margin: var(--space-xs) var(--space-sm) 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .sf-note.is-error {
    margin-inline: 0;
    color: var(--error);
  }

  .sf-groups {
    display: flex;
    flex: 1 1 auto;
    flex-direction: column;
  }

  .sf-match {
    padding: var(--space-xs) var(--space-sm);
    border-bottom: 1px solid var(--border);
  }

  .sf-range.sf-within {
    grid-template-columns: minmax(0, 1fr) minmax(0, 2fr);
  }

  .sf-group {
    border-bottom: 1px solid var(--border);
  }

  .sf-group-head {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    width: 100%;
    padding: var(--space-xs) var(--space-sm);
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-align: left;
    text-transform: uppercase;
    cursor: pointer;
  }

  .sf-group-head:hover,
  .sf-group-head:focus-visible {
    color: var(--text-bright);
    outline: none;
  }

  .sf-group-head svg {
    flex: none;
    transition: transform var(--dur-press) var(--ease-out);
  }

  .sf-group.open .sf-group-head svg {
    transform: rotate(90deg);
  }

  .sf-dot {
    width: var(--space-3xs);
    height: var(--space-3xs);
    border-radius: var(--radius-pill);
    background: var(--primary);
  }

  .sf-group-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    padding: 0 var(--space-sm) var(--space-sm);
  }

  .sf-row {
    display: grid;
    grid-template-columns: 5.5rem minmax(0, 1fr);
    align-items: center;
    gap: var(--space-xs);
    min-height: var(--space-lg);
  }

  .sf-label {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .sf-row :global(.combo-trigger) {
    min-height: var(--space-lg);
    padding-block: var(--space-3xs);
    font-size: var(--fs-xs);
  }

  .sf-rating {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
  }

  .sf-rating-op {
    flex: none;
  }

  .sf-rating-op button {
    min-width: 1.45rem;
    padding-inline: var(--space-3xs);
    font: 700 var(--fs-2xs) / 1 var(--mono);
  }

  .sf-stars,
  .sf-colors {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
  }

  .sf-star {
    display: grid;
    place-items: center;
    width: var(--space-md);
    height: var(--space-lg);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--border-light);
    cursor: pointer;
  }

  .sf-star.active,
  .sf-star:hover {
    color: var(--primary);
  }

  .sf-segment {
    display: grid;
    grid-auto-columns: minmax(0, 1fr);
    grid-auto-flow: column;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }

  .sf-segment button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    min-height: var(--space-lg);
    padding: var(--space-3xs) 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    cursor: pointer;
  }

  /* The three flag states read by their glyph; their names stay for screen
     readers and the tooltip, the segment is too narrow to spell them. */
  .sf-sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .sf-segment button + button {
    box-shadow: inset 1px 0 0 var(--border);
  }

  .sf-segment button.active {
    background: var(--primary-bg);
    color: var(--primary);
  }

  .sf-color {
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    cursor: pointer;
  }

  .sf-color.active {
    outline: 2px solid var(--primary);
    outline-offset: 1px;
  }

  .sf-range {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: var(--space-3xs);
    color: var(--text-muted);
  }

  .sf-range input,
  .sf-date,
  .sf-save input {
    width: 100%;
    min-width: 0;
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text);
    font-size: var(--fs-xs);
  }

  .sf-foot {
    position: sticky;
    bottom: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    padding: var(--space-xs) var(--space-sm);
    border-top: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  .sf-save {
    display: flex;
    gap: var(--space-2xs);
  }

  .sf-save input {
    flex: 1 1 auto;
  }
</style>
