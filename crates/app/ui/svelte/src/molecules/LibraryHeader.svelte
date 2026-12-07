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
  import MapPinIcon from '../atoms/MapPinIcon.svelte';
  import PeopleIcon from '../atoms/PeopleIcon.svelte';
  import LibrarySortSelect from './LibrarySortSelect.svelte';
  import LibraryViewToggle from './LibraryViewToggle.svelte';
  import LibraryWorkspaceSwitch from './LibraryWorkspaceSwitch.svelte';
  import SuiteHeader from './SuiteHeader.svelte';
  import { filterDrawer, toggleFilterDrawer } from '../lib/library/filter-drawer.svelte.js';
  import { countConditions } from './LibrarySmartFilterPanel.svelte';
  import { t } from '../lib/library-bridge.js';
  import { libraryFilter, applySearchText } from '../lib/library/library-filter.svelte.js';
  import { libraryView, toggleMap, togglePeople } from '../lib/library/library-view.svelte.js';
  import { libraryHeader } from '../lib/library/library-header.svelte.js';
  import { libraryBrowser, photoSortOf, setBrowserSort } from '../lib/library/library-browser.svelte.js';
  import { PHOTO_SORT_OPTIONS, parsePhotoSort } from '../lib/library/photo-sort.js';

  const BROWSE_SORT_OPTIONS = [
    { value: 'name:asc', key: 'name', dir: 'asc', label: 'catalog.sortNameAsc' },
    { value: 'name:desc', key: 'name', dir: 'desc', label: 'catalog.sortNameDesc' },
    { value: 'count:desc', key: 'count', dir: 'desc', label: 'catalog.sortCountDesc' },
    { value: 'count:asc', key: 'count', dir: 'asc', label: 'catalog.sortCountAsc' },
    { value: 'date:desc', key: 'date', dir: 'desc', label: 'catalog.sortDateDesc' },
    { value: 'date:asc', key: 'date', dir: 'asc', label: 'catalog.sortDateAsc' },
  ];

  const CLEAR_DEBOUNCE_MS = 300;

  let searchText = $state(libraryFilter.text);
  $effect(() => {
    searchText = libraryFilter.text;
  });

  // Text searches on Enter; an emptied field drops the search by itself.
  $effect(() => {
    if (searchText.trim() || !libraryFilter.text) return;
    const timer = setTimeout(() => applySearchText(''), CLEAR_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  });

  const view = $derived(libraryHeader.views[libraryView.mode] || {});
  const browseKind = $derived(
    libraryView.mode === 'folders' ? 'folder' : libraryView.mode === 'collections' ? 'collection' : null,
  );
  const browseSort = $derived(
    browseKind === 'folder'
      ? libraryBrowser.folderSort
      : browseKind === 'collection'
        ? libraryBrowser.collectionSort
        : null,
  );

  function selectBrowseSort(sortValue) {
    const [key, dir] = sortValue.split(':');
    setBrowserSort(browseKind, { key, dir });
  }

  const sortControls = $derived.by(() => {
    if (!browseKind) return view.sort ? [view.sort] : [];
    const controls = [];
    if (view.browseSortable !== false) {
      controls.push({
        id: 'cards',
        subject: browseKind === 'folder' ? 'catalog.sortSubjectFolders' : 'catalog.sortSubjectCollections',
        icon: browseKind === 'folder' ? 'folder' : 'collection',
        options: BROWSE_SORT_OPTIONS,
        value: browseSort ? `${browseSort.key}:${browseSort.dir}` : 'name:asc',
        onchange: selectBrowseSort,
      });
    }
    if (libraryBrowser.photoCount > 0) {
      controls.push({
        id: 'photos',
        subject: 'catalog.sortSubjectPhotos',
        icon: 'cover',
        options: PHOTO_SORT_OPTIONS,
        value: `${photoSortOf().key}:${photoSortOf().dir}`,
        onchange: (sortValue) => setBrowserSort('photo', parsePhotoSort(sortValue)),
      });
    }
    return controls;
  });

  const filterCount = $derived(countConditions(libraryFilter.facets));
  const filtersOpen = $derived(filterDrawer.open && filterDrawer.mode === 'filters');
</script>

<SuiteHeader bind:search={searchText} placeholder={t('catalog.searchAction')} clearLabel={t('catalog.filtersClearSearch')} onsearch={applySearchText}>
  {#snippet views()}
    <LibraryViewToggle labelled />
  {/snippet}

  {#snippet tools()}
    {#each sortControls as control (control.id ?? 'search')}
      <span class="suite-header-divider" aria-hidden="true"></span>
      <LibrarySortSelect
        options={control.options}
        value={control.value}
        onchange={control.onchange}
        subject={sortControls.length > 1 ? control.subject : ''}
        subjectIcon={sortControls.length > 1 ? control.icon : ''}
      />
    {/each}
    <span class="suite-header-divider" aria-hidden="true"></span>
    <Button
      variant="ghost"
      size="sm"
      selected={filtersOpen || filterCount > 0}
      aria-pressed={filtersOpen}
      aria-controls="lib-filter-drawer"
      onclick={() => toggleFilterDrawer()}
    >
      <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
        <path d="M2 3h12L9.5 8.5V13l-3 1.5V8.5z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" />
      </svg>
      <span>{t('catalog.filtersOpen')}</span>
      {#if filterCount}<span class="lib-header-count">{filterCount}</span>{/if}
    </Button>
    <span class="suite-header-divider" aria-hidden="true"></span>
    <Button
      variant="ghost"
      size="sm"
      selected={libraryView.mode === 'people'}
      aria-pressed={libraryView.mode === 'people'}
      aria-label={t('people.title')}
      onclick={togglePeople}
    >
      <PeopleIcon />
    </Button>
    <Button
      variant="ghost"
      size="sm"
      selected={libraryView.mode === 'map'}
      aria-pressed={libraryView.mode === 'map'}
      aria-label={t('catalog.viewMap')}
      onclick={toggleMap}
    >
      <MapPinIcon />
    </Button>
    <!-- Last: the first control of the bar is the way back to every photo. -->
    <span class="suite-header-divider" aria-hidden="true"></span>
    <LibraryWorkspaceSwitch />
  {/snippet}
</SuiteHeader>

<style>
  .lib-header-count {
    display: grid;
    place-items: center;
    min-width: var(--space-md);
    height: var(--space-md);
    border-radius: var(--radius-pill);
    background: var(--primary);
    color: var(--primary-contrast);
    font: 700 var(--fs-3xs) / 1 var(--mono);
  }
</style>
