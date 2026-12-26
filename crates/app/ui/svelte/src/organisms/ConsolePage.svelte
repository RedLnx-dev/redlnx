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
  import { onMount } from 'svelte';
  import AboutIsland from '../molecules/AboutIsland.svelte';
  import Button from '../atoms/Button.svelte';
  import CoffeeIcon from '../atoms/CoffeeIcon.svelte';
  import FolderIcon from '../atoms/FolderIcon.svelte';
  import Skeleton from '../atoms/Skeleton.svelte';
  import EditDialog from '../molecules/EditDialog.svelte';
  import FeedbackDialog from '../molecules/FeedbackDialog.svelte';
  import InfoBox from '../molecules/InfoBox.svelte';
  import PillSwitch from '../molecules/PillSwitch.svelte';
  import SupportTile from '../molecules/SupportTile.svelte';
  import { CHANGELOG, LATEST_RELEASE_COUNTS, parseChangelog } from '../lib/changelog.js';
  import { KOFI_URL, openExternal } from '../lib/external-links.js';
  import ConsoleCarousel from '../molecules/ConsoleCarousel.svelte';
  import { t, navigateToEdit, onSectionChanged, EDIT_SECTIONS } from '../lib/shell-bridge.js';
  import { core } from '../lib/store-bridge.js';
  import {
    catalogPath,
    openLibraryCollection,
    openLibraryFolder,
  } from '../lib/library/library-navigate.js';
  import { developScope } from '../lib/library/develop-scope.svelte.js';
  import { reopenOnboarding } from '../lib/onboarding-events.js';
  import { checkForUpdate, startUpdateChecks, updateCheck } from '../lib/update-check.svelte.js';
  import { folderSummary, libraryCollectionCards, librarySearch, listen, showToast } from '../lib/library-bridge.js';
  import { catalogFolder } from '../lib/catalog-folder.svelte.js';
  import { importIngress, openImport } from '../lib/library/library-ingress.svelte.js';
  import { ensureScopeCover, scopeCoverPhoto, scopeCoverUrl, scopeStrip } from '../lib/library/scope-cover.svelte.js';
  import { ensurePhotoCover, photoCoverUrl } from '../lib/library/photo-cover.svelte.js';
  import { collectionTreeBrowse, ensureCollectionTree } from '../lib/library/library-browse.svelte.js';
  import { buildCollectionTree, pinnedCollections } from '../lib/library/collection-tree.js';
  import { ensureFavouritePhotos, favouritePhotos } from '../lib/library/favourite-photos.svelte.js';
  import { requestLibraryReveal, setBrowserLocation } from '../lib/library/library-browser.svelte.js';
  import { sendToBatch } from '../lib/library/scope-actions.js';
  import { scopeMenu } from '../lib/context-menu-rows.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { revealInFileManager } from '../lib/reveal-action.js';
  import { readCollectionHistory } from '../../features/recent-collections.js';
  import { recentFolders, folderLabel } from '../lib/console-recent-folders.js';
  import { readResume } from '../../features/home-resume.js';
  import {
    onHomeData,
    signalConsoleReady,
    getBuildInfo,
  } from '../lib/console-bridge.js';

  // The one place the repository address lives in the console.
  const REPO_URL = 'https://github.com/RedLnx-dev/redlnx';
  onMount(startUpdateChecks);
  const RELEASES_URL = `${REPO_URL}/releases`;
  // How many recent folders or collections the gallery shows.
  const BENTO_CARDS = 5;
  const SKELETON_SLOTS = Array.from({ length: BENTO_CARDS }, (_, index) => index);
  const AGO_UNITS = [['year', 31536e6], ['month', 2592e6], ['week', 6048e5], ['day', 864e5], ['hour', 36e5], ['minute', 6e4]];
  // One formatter per language, not one per cover per repaint.
  const agoFormats = new Map();
  function agoFormat() {
    const language = document.documentElement.lang || 'en';
    if (!agoFormats.has(language)) {
      agoFormats.set(language, new Intl.RelativeTimeFormat(language, { numeric: 'auto' }));
    }
    return agoFormats.get(language);
  }
  // The views of the one gallery, in the order of their tabs.
  const BENTO_VIEWS = [
    { id: 'work', labelKey: 'home.backToWork' },
    { id: 'imports', labelKey: 'home.recentImports' },
    { id: 'collections', labelKey: 'home.favouriteCollections', emptyKey: 'home.noFavouriteCollections' },
    { id: 'photos', labelKey: 'home.favouritePhotos', emptyKey: 'home.noFavouritePhotos' },
  ];
  const FAVOURITE_PHOTOS_SHOWN = 24;

  let resume = $state(readResume());
  let folderRows = $state([]);
  let collectionCards = $state([]);
  let collectionHistory = $state(readCollectionHistory());
  let notesOpen = $state(false);
  let feedbackOpen = $state(false);
  // A newer release's notes come first. Its body holds the sections of one
  // release without the heading the parser starts a release at.
  const releaseNotes = $derived(
    updateCheck.newer && updateCheck.notes.trim()
      ? [...parseChangelog(`## ${updateCheck.latest}\n${updateCheck.notes}`), ...CHANGELOG]
      : CHANGELOG,
  );
  let build = $state(null);
  let foldersSettled = $state(false);
  let collectionsSettled = $state(false);
  // The view last chosen is the one the Console opens on.
  const VIEW_KEY = 'redlnx.console.galleryView';
  function storedView() {
    try {
      const stored = localStorage.getItem(VIEW_KEY);
      return BENTO_VIEWS.some((view) => view.id === stored) ? stored : 'work';
    } catch (_) {
      return 'work';
    }
  }
  let bentoView = $state(storedView());
  function chooseView(id) {
    bentoView = id;
    try {
      localStorage.setItem(VIEW_KEY, id);
    } catch (_) {
      return;
    }
  }
  let heroSettled = $state(false);
  let heroPainted = $state(false);
  let heroPortrait = $state(false);
  let pageEl = $state();
  let dragging = $state(false);

  function refreshConsole() {
    resume = readResume();
    ensureCollectionTree();
    void ensureFavouritePhotos();
    collectionHistory = readCollectionHistory();
    void refreshCollections();
    void refreshFolders();
  }

  // A visit to Home sends home-data after the section switch, so this also
  // refreshes once per visit; a hidden Console catches up on its next one.
  $effect(() =>
    onHomeData(() => {
      if (core.getState().currentSection === 'home') refreshConsole();
    }),
  );
  refreshConsole();
  void getBuildInfo()
    .then((info) => (build = info))
    .catch(() => {});

  const resumePath = $derived(resume?.kind === 'develop' ? resume.path : null);
  const resumeCover = $derived(resumePath ? photoCoverUrl(resumePath, 'viewer') : null);

  $effect(() => {
    void resumeCover;
    heroPortrait = false;
  });

  function resumeImageLoaded(event) {
    const image = event.currentTarget;
    heroPortrait = image.naturalHeight > image.naturalWidth;
    heroPainted = true;
  }
  // "3 days ago": the gap is worded by the platform, in the app's language.
  // Under a minute it is "now": the platform's zero minutes reads "this minute".
  function ago(at) {
    if (!Number.isFinite(at)) return '';
    const gap = at - Date.now();
    const [unit, size] = AGO_UNITS.find(([, ms]) => Math.abs(gap) >= ms) ?? ['second', Infinity];
    return agoFormat().format(Math.round(gap / size) || 0, unit);
  }
  const samePhoto = (left, right) =>
    Boolean(left && right) && String(left).replaceAll('\\', '/').toLowerCase() === String(right).replaceAll('\\', '/').toLowerCase();
  // The resume photo's folder or collection would open on that same photo,
  // a duplicate beside the resume card, so its cover is taken further in.
  const SCOPE_FACETS = { folder: 'folder', collection: 'collection_id' };
  const DISTANT_POOL = 120;
  let distantCovers = $state({});
  const distantAsked = new Set();

  // The photos a scope shows, when the resume photo is one of them.
  function shownWithResume(kind, key) {
    const shown = [scopeCoverPhoto(kind, key), ...scopeStrip(kind, key)].filter(Boolean);
    return resumePath && shown.some((photo) => samePhoto(photo.path, resumePath)) ? shown : null;
  }

  async function findDistantCover(kind, key, shown) {
    const id = `${kind}|${key}`;
    if (distantAsked.has(id)) return;
    distantAsked.add(id);
    try {
      const response = await librarySearch('', { [SCOPE_FACETS[kind]]: key }, DISTANT_POOL);
      const pick = (response?.hits || [])
        .filter((hit) => hit?.asset_id && hit.path && !shown.some((photo) => samePhoto(photo.path, hit.path)))
        .at(-1);
      if (!pick) return;
      await ensurePhotoCover(pick.path, 'grid', pick.asset_id);
      distantCovers = { ...distantCovers, [id]: { assetId: String(pick.asset_id), path: pick.path } };
    } catch {
      void 0;
    }
  }

  // Cover plus strip of further photos. The focused cover asks for the viewer
  // preview: a thumbnail is soft at focus size.
  function scopeFace(kind, key) {
    const distant = shownWithResume(kind, key) && distantCovers[`${kind}|${key}`];
    const photo = distant || scopeCoverPhoto(kind, key);
    return {
      cover: (distant && photoCoverUrl(distant.path, 'grid')) || scopeCoverUrl(kind, key),
      thumbs: scopeStrip(kind, key),
      ...(photo && {
        coverLarge: photoCoverUrl(photo.path, 'viewer'),
        ensureLarge: () => ensurePhotoCover(photo.path, 'viewer', photo.assetId),
      }),
    };
  }
  const folders = $derived(recentFolders(folderRows, BENTO_CARDS));
  const collectionParents = $derived(
    new Map(
      (collectionTreeBrowse.data || []).map((row) => [String(row.id), row.parent_id ? String(row.parent_id) : null]),
    ),
  );
  function isAncestor(ancestor, id) {
    for (let at = collectionParents.get(String(id)); at; at = collectionParents.get(at)) {
      if (at === String(ancestor)) return true;
    }
    return false;
  }
  // Of a collection and one nested in it only the more recent visit counts,
  // or the same photos show twice.
  const recentCollections = $derived(
    collectionHistory
      .map((entry) => ({ card: collectionCards.find((card) => card.id === entry.id), at: entry.ts }))
      .filter((entry) => entry.card)
      .filter(
        ({ card }, index, list) =>
          !list.slice(0, index).some((earlier) => isAncestor(earlier.card.id, card.id) || isAncestor(card.id, earlier.card.id)),
      )
      .slice(0, BENTO_CARDS),
  );
  const importCards = $derived(
    folders.map((folder) => {
      const face = scopeFace('folder', folder.dir);
      const at = Date.parse(folder.last_import_ts);
      return {
        key: `folder:${folder.dir}`,
        scope: 'folder',
        dnd: true,
        at,
        ago: ago(at),
        label: folderLabel(folder.dir),
        ...face,
        meta: t('home.folderPhotos', { count: folder.count }),
        extra: hiddenCount(folder.dir, face.thumbs.length),
        contextRows: () => folderMenu(folder),
        open: () => openLibraryFolder(folder.dir),
        ensureCover: () => ensureScopeCover('folder', folder.dir),
      };
    }),
  );
  const workCards = $derived(
    recentCollections.map(({ card, at }) => {
      const face = scopeFace('collection', card.id);
      return {
        key: `collection:${card.id}`,
        scope: 'collection',
        dnd: true,
        at,
        ago: ago(at),
        label: card.name,
        ...face,
        meta: t('home.folderPhotos', { count: card.count }),
        extra: Math.max(card.count - face.thumbs.length - 1, 0),
        contextRows: () => collectionMenu(card),
        open: () => openLibraryCollection(card.id),
        ensureCover: () => ensureScopeCover('collection', card.id, card.cover_asset_id),
      };
    }),
  );
  // Pinned collections in their manual order, with the counts and covers the
  // cards already carry.
  const favouriteCollections = $derived(
    pinnedCollections(buildCollectionTree(collectionTreeBrowse.data))
      .map((node) => collectionCards.find((card) => card.id === node.id))
      .filter(Boolean),
  );
  const favouritePhotoItems = $derived(favouritePhotos.items.slice(0, FAVOURITE_PHOTOS_SHOWN));
  const favouritesSettled = $derived(
    (collectionTreeBrowse.loaded || Boolean(collectionTreeBrowse.error)) && collectionsSettled && favouritePhotos.loaded,
  );

  $effect(() => {
    for (const card of favouriteCollections) void ensureScopeCover('collection', card.id, card.cover_asset_id);
  });

  $effect(() => {
    const scopes = [
      ...folders.map((folder) => ['folder', folder.dir]),
      ...recentCollections.map(({ card }) => ['collection', card.id]),
      ...favouriteCollections.map((card) => ['collection', card.id]),
    ];
    for (const [kind, key] of scopes) {
      const shown = shownWithResume(kind, key);
      if (shown) void findDistantCover(kind, key, shown);
    }
  });

  $effect(() => {
    for (const item of favouritePhotoItems) void ensurePhotoCover(item.path, 'grid', item.assetId);
  });

  const favouriteCollectionCards = $derived(
    favouriteCollections.map((card) => {
      const face = scopeFace('collection', card.id);
      return {
        key: `collection:${card.id}`,
        scope: 'collection',
        dnd: true,
        label: card.name,
        ...face,
        meta: t('home.photosCount', { count: card.count }),
        extra: Math.max(card.count - face.thumbs.length - 1, 0),
        contextRows: () => collectionMenu(card),
        open: () => openLibraryCollection(card.id),
      };
    }),
  );
  const favouritePhotoCards = $derived(
    favouritePhotoItems.map((item) => ({
      key: `photo:${item.assetId}`,
      scope: 'photo',
      label: folderLabel(item.path),
      cover: photoCoverUrl(item.path, 'grid'),
      // The grid thumbnail is soft at the size of the focus: the photo in
      // focus asks for the viewer's.
      coverLarge: photoCoverUrl(item.path, 'viewer'),
      ensureLarge: () => ensurePhotoCover(item.path, 'viewer', item.assetId),
      openLabel: t('home.resumeAction'),
      open: () => openFavourite(item.path),
    })),
  );

  const viewCards = $derived({
    work: workCards,
    imports: importCards,
    collections: favouriteCollectionCards,
    photos: favouritePhotoCards,
  });
  const viewSettled = $derived({
    work: collectionsSettled,
    imports: foldersSettled,
    collections: favouritesSettled,
    photos: favouritesSettled,
  });
  // An empty recent view yields to one with covers (a first run lands on the
  // imports); an empty favourites view stays.
  const activeView = $derived.by(() => {
    const chosen = BENTO_VIEWS.find((view) => view.id === bentoView);
    if (chosen.emptyKey || viewCards[bentoView].length || !viewSettled[bentoView]) return bentoView;
    return BENTO_VIEWS.find((view) => viewCards[view.id].length)?.id ?? bentoView;
  });
  const bentoCards = $derived(viewCards[activeView]);

  $effect(() => {
    if (!resumePath) {
      heroSettled = true;
      heroPainted = true;
      return;
    }
    void ensurePhotoCover(resumePath, 'viewer').finally(() => (heroSettled = true));
  });

  const heroLoading = $derived(!!resumePath && !resumeCover && !heroSettled);
  const bentoLoading = $derived(!bentoCards.length && !viewSettled[activeView]);
  const heroReady = $derived(
    !resumePath || (heroSettled && (!resumeCover || heroPainted)),
  );
  const consoleReady = $derived(!bentoLoading && favouritesSettled && heroReady);

  $effect(() => {
    if (consoleReady) signalConsoleReady();
  });

  async function refreshFolders() {
    try {
      folderRows = await folderSummary();
    } catch {
      folderRows = [];
    } finally {
      foldersSettled = true;
    }
  }

  async function refreshCollections() {
    try {
      collectionCards = await libraryCollectionCards();
    } catch {
      collectionCards = [];
    } finally {
      collectionsSettled = true;
    }
  }

  function folderCount(dir) {
    return folderRows.find((row) => row.dir === dir)?.count ?? 0;
  }

  function hiddenCount(dir, shown) {
    return Math.max(folderCount(dir) - shown - 1, 0);
  }

  async function sendScopeToBatch(kind, key, label) {
    try {
      const outcome = await sendToBatch(kind, key, label);
      if (outcome.error) showToast(t(`catalog.${outcome.error}`), 'warning');
    } catch (failure) {
      showToast(String(failure), 'error');
    }
  }

  function folderMenu(folder) {
    const label = folderLabel(folder.dir);
    return scopeMenu({
      editInBatch: () => sendScopeToBatch('folder', folder.dir, label),
      reveal: () => revealInFileManager(folder.dir),
    });
  }

  function collectionMenu(card) {
    return scopeMenu({
      editInBatch: () => sendScopeToBatch('collection', card.id, card.name),
    });
  }

  $effect(() => {
    const resumable = () => Boolean(resumePath);
    return registerShortcutHandler('home.resumeDevelop', {
      when: resumable,
      enabled: resumable,
      run: () => openDevelop(resumePath),
    });
  });

  // Files dropped anywhere on a visible Console open the Import with them; the
  // import tile lights up while a drag is over the window.
  $effect(() => {
    const visible = () => !catalogFolder.onboarding && !importIngress.open && pageEl?.offsetParent != null;
    const handlers = {
      'tauri://drag-enter': () => (dragging = visible()),
      'tauri://drag-leave': () => (dragging = false),
      'tauri://drag-drop': (event) => {
        dragging = false;
        const paths = event?.payload?.paths || [];
        if (paths.length && visible()) openImport(paths);
      },
    };
    let disposed = false;
    const unlisteners = [];
    for (const [name, handler] of Object.entries(handlers)) {
      listen(name, handler).then((dispose) => {
        if (disposed) dispose();
        else unlisteners.push(dispose);
      });
    }
    return () => {
      disposed = true;
      unlisteners.forEach((dispose) => dispose());
    };
  });

  function openDevelop(path) {
    if (!path) return;
    window.dispatchEvent(
      new CustomEvent('redlnx:develop-photo', { detail: { path } }),
    );
    navigateToEdit();
  }

  // Straight back from Develop to the library, it lands where Develop's scope
  // button leads (the photo's collection, else its folder), on the photo.
  // Read at the return: while the photo opens, Develop resolves its scope again
  // for the photo it still shows, which supersedes a lookup made from here.
  let stopFavouriteReturn = () => {};
  function openFavourite(path) {
    openDevelop(path);
    stopFavouriteReturn();
    stopFavouriteReturn = onSectionChanged((section) => {
      if (Object.values(EDIT_SECTIONS).includes(section)) return;
      stopFavouriteReturn();
      const { kind, key, path: shown } = developScope;
      if (section !== 'catalog' || !key || !shown) return;
      const scope = kind === 'collection' ? key : catalogPath(key);
      setBrowserLocation(kind, scope);
      requestLibraryReveal(kind, scope, catalogPath(shown));
    });
  }

  const version = $derived(
    build ? build.versionLabel || `v${build.version || '0.0.0'}` : '',
  );

</script>

{#snippet cardSkeletons()}
  <div class="bento-card-grid">
    {#each SKELETON_SLOTS as slot (slot)}
      <div class="bento-card-skeleton"><Skeleton /></div>
    {/each}
  </div>
{/snippet}

<div class="console-page" bind:this={pageEl}>
  <section class="console-bento">
    <article
      class="bento-resume surface-panel top-accent console-squircle"
      class:has-cover={!!resumeCover || heroLoading}
      class:portrait={heroPortrait}
    >
      {#if resumeCover}
        <div class="bento-resume-media">
          {#if heroPortrait}
            <img class="resume-backdrop" src={resumeCover} alt="" aria-hidden="true" />
          {/if}
          <img
            class="resume-photo"
            src={resumeCover}
            alt=""
            onload={resumeImageLoaded}
            onerror={() => (heroPainted = true)}
          />
        </div>
      {:else if heroLoading}
        <div class="bento-resume-media"><Skeleton /></div>
      {/if}
      <div class="bento-resume-copy">
        {#if resume}
          <b>{t('home.resumeLead')}</b>
          <span>{t('home.resumeDevelop', { name: resume.name || '' })}</span>
          <div class="bento-resume-action">
            <Button variant="primary" size="sm" onclick={() => openDevelop(resumePath)}>
              {t('home.resumeAction')}
            </Button>
          </div>
        {:else}
          <b>{t('home.resumeEmpty')}</b>
        {/if}
      </div>
    </article>

    <article class="bento-cards surface-panel console-squircle">
      <div class="bento-switch">
        <PillSwitch
          options={BENTO_VIEWS.map((view) => ({
            id: view.id,
            label: t(view.labelKey),
            disabled: !view.emptyKey && viewSettled[view.id] && !viewCards[view.id].length,
          }))}
          value={activeView}
          onchange={chooseView}
        />
      </div>
      {#if bentoLoading}
        {@render cardSkeletons()}
      {:else if bentoCards.length}
        {#key activeView}
          <ConsoleCarousel
            items={bentoCards}
            openLabel={t('home.openInCollection')}
            menuLabel={t('catalog.collectionsOptions')}
            onthumb={(thumb) => openDevelop(thumb.path)}
          >
            {#snippet placeholder(card)}
              {#if card.scope === 'folder'}
                <FolderIcon />
              {:else if card.scope === 'collection'}
                <svg viewBox="0 0 24 24" width="32" height="32" aria-hidden="true">
                  <path d="M4 8l8-4 8 4-8 4z M4 12l8 4 8-4 M4 16l8 4 8-4" fill="none" stroke="currentColor" stroke-width="1.4" />
                </svg>
              {/if}
            {/snippet}
          </ConsoleCarousel>
        {/key}
      {:else}
        <p class="bento-empty">{t(BENTO_VIEWS.find((view) => view.id === activeView)?.emptyKey ?? 'home.none')}</p>
      {/if}
    </article>
  </section>

  {#snippet notes()}
    {#each releaseNotes as block, index (index)}
      {#if block.kind === 'release'}
        <h3>{block.text}</h3>
      {:else if block.kind === 'section'}
        <h4>{block.text}</h4>
      {:else if block.kind === 'pre'}
        <pre class="release-ascii">{block.text}</pre>
      {:else}
        <p class:item={block.kind === 'item'}>
          {#each block.parts as part, partIndex (partIndex)}
            {#if part.strong}<strong>{part.text}</strong>{:else if part.code}<code>{part.text}</code>{:else}{part.text}{/if}
          {/each}
        </p>
      {/if}
    {/each}
  {/snippet}

  <section class="console-lower">
    <button type="button" class="bento-import console-squircle" class:dragging onclick={() => openImport()}>
      <svg viewBox="0 0 16 16" width="32" height="32" aria-hidden="true">
        <path class="import-arrow" d="M8 2.5v8M4.5 7 8 10.5 11.5 7" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" />
        <path d="M3 13.5h10" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" />
      </svg>
      <span class="import-title">{t('home.importAction')}</span>
    </button>

    <InfoBox
      kicker={t('home.releaseNotes')}
      kickerNote={version}
      aside={t('home.anyFeedback')}
      onaside={() => (feedbackOpen = true)}
      meta={LATEST_RELEASE_COUNTS.improvements + LATEST_RELEASE_COUNTS.fixes ? t('home.releaseNotesCounts', LATEST_RELEASE_COUNTS) : ''}
      link={t('home.readMore')}
      onlink={() => (notesOpen = true)}
      action={updateCheck.newer
        ? t('home.updateNow', { version: updateCheck.latest })
        : updateCheck.checking
          ? t('home.checkingUpdates')
          : updateCheck.error
            ? t('home.updateCheckFailed')
            : updateCheck.checked
              ? t('home.upToDate')
              : t('home.checkForUpdates')}
      onaction={() => (updateCheck.newer ? openExternal(updateCheck.url || RELEASES_URL) : checkForUpdate(true))}
    >
      <div class="release-notes preview">{@render notes()}</div>
    </InfoBox>

    <EditDialog open={notesOpen} title={t('home.releaseNotes')} onclose={() => (notesOpen = false)}>
      <div class="release-notes full">{@render notes()}</div>
    </EditDialog>

    <FeedbackDialog open={feedbackOpen} issuesUrl={`${REPO_URL}/issues/new`} onclose={() => (feedbackOpen = false)} />

    <SupportTile
      title={t('home.fundTitle')}
      action={t('home.fundCta')}
      onaction={() => openExternal(KOFI_URL)}
      secondary={t('home.starCta')}
      onsecondary={() => openExternal(REPO_URL)}
    >
      {#snippet titleIcon()}<CoffeeIcon />{/snippet}
      {#snippet secondaryIcon()}
        <svg viewBox="0 0 18 18" width="12" height="12" fill="currentColor" aria-hidden="true">
          <path d="M9 0.5l1.97 5.79 6.11 0.08-4.89 3.67 1.81 5.84L9 12.35l-5 3.53 1.81-5.84L0.92 6.37l6.11-0.08z" />
        </svg>
      {/snippet}
      <span class="support-lead">{t('home.supportLead')}</span>
      {t('home.supportBody')}
    </SupportTile>

    <article class="bento-about surface-panel console-squircle">
      <AboutIsland label={t} {version} aboutOnMark ontutorial={reopenOnboarding} />
    </article>
  </section>
</div>

<style>
  .console-page {
    --console-card-min: 8rem;
    --console-brand-size: clamp(calc(var(--space-xl) * 2), 11dvh, calc(var(--space-xl) * 3));
  }

  /* The bento takes every pixel the lower row leaves, so a tall screen grows
     the photos instead of opening a gap above the lower row. */
  .console-bento {
    display: grid;
    flex: 1;
    grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
    grid-template-rows: minmax(0, 1fr);
    gap: var(--space-md);
    margin-bottom: var(--space-md);
  }

  .bento-resume {
    position: relative;
    isolation: isolate;
    display: flex;
    grid-row: 1;
    grid-column: 1;
    flex-direction: column;
    min-height: calc(var(--space-xl) * 7);
    min-width: 0;
    padding: 0;
    overflow: hidden;
  }

  .bento-resume-media {
    display: grid;
    min-height: 0;
    min-width: 0;
    overflow: hidden;
    background: var(--media-bg);
  }

  .bento-resume-media img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: center center;
  }

  .bento-resume-copy {
    position: relative;
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--space-3xs);
    margin-top: auto;
    min-width: 0;
    padding: var(--space-md);
  }

  .bento-resume.has-cover .bento-resume-media {
    position: absolute;
    inset: 0;
  }

  .bento-resume.has-cover .bento-resume-copy {
    background: linear-gradient(
      to top,
      var(--bg-elevated) 40%,
      color-mix(in srgb, var(--bg-elevated) 72%, transparent) 70%,
      transparent 100%
    );
  }

  .portrait .bento-resume-media img {
    position: absolute;
    inset: 0;
  }

  .portrait .bento-resume-media .resume-backdrop {
    filter: blur(var(--cover-backdrop-blur));
    transform: scale(var(--cover-backdrop-scale));
    opacity: var(--cover-backdrop-opacity);
  }

  .portrait .bento-resume-media .resume-photo {
    left: 50%;
    right: auto;
    width: auto;
    max-width: 100%;
    object-fit: contain;
    transform: translateX(-50%);
    mask-image: var(--cover-portrait-mask);
  }

  .bento-resume-copy b {
    color: var(--text-bright);
    font-size: var(--fs-md);
    line-height: 1.3;
  }

  .bento-resume-copy span {
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bento-resume-action {
    align-self: flex-end;
    margin-top: var(--space-sm);
  }

  .bento-cards {
    display: flex;
    grid-row: 1;
    grid-column: 2;
    flex-direction: column;
    gap: var(--space-2xs);
    min-width: 0;
    min-height: 0;
  }

  .bento-empty {
    margin: auto;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .bento-switch {
    display: flex;
    justify-content: flex-end;
    min-width: 0;
    margin-bottom: var(--space-sm);
  }

  /* The gallery's own outline while it loads: a focus, its neighbour, then
     slivers, in the shares the gallery gives them. */
  .bento-card-grid {
    display: flex;
    flex: 1;
    gap: var(--space-xs);
    min-height: var(--console-card-min);
  }

  .bento-card-skeleton {
    flex: 1.3 1 0;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    corner-shape: superellipse(2.4);
  }
  .bento-card-skeleton:first-child {
    flex-grow: 5;
  }
  .bento-card-skeleton:nth-child(2) {
    flex-grow: 2.2;
  }

  .bento-about {
    --about-mark-size: var(--console-brand-size);
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    min-width: 0;
  }

  /* The Train dropzone's look: the whole tile is the drop target and the
     button. Pointing at it wakes the border and bobs the arrow; a file drag
     over the window arms it in the accent. */
  .bento-import {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    min-width: 0;
    padding: var(--space-md);
    color: var(--text-muted);
    background: transparent;
    border: 2px dashed var(--border-light);
    font: inherit;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .bento-import:hover,
  .bento-import:focus-visible {
    outline: none;
    color: var(--text-bright);
    border-color: var(--text-muted);
  }

  .bento-import.dragging {
    color: var(--primary);
    background: var(--primary-bg);
    border-style: solid;
    border-color: var(--primary);
  }

  .bento-import:hover .import-arrow,
  .bento-import:focus-visible .import-arrow,
  .bento-import.dragging .import-arrow {
    animation: import-bob 700ms var(--ease-loop) infinite alternate;
  }

  :global(:root[data-motion='off']) .bento-import .import-arrow {
    animation: none;
  }

  @keyframes import-bob {
    from {
      transform: translateY(-1px);
    }
    to {
      transform: translateY(1.5px);
    }
  }

  .import-title {
    color: var(--text-bright);
    font: 700 var(--fs-md) / 1.3 var(--mono);
    letter-spacing: var(--track-caps);
    text-align: center;
    text-transform: uppercase;
    text-wrap: balance;
  }

  .dragging .import-title {
    color: var(--primary);
  }

  .release-notes {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
  }
  /* At least the release heading and two lines of notes, more when the card
     is taller; what does not fit fades out, and Read more opens the whole
     notes in a dialog. */
  .release-notes.preview {
    flex: 1 1 0;
    min-height: calc(var(--fs-sm) * 1.3 + var(--space-xs) + var(--fs-xs) * 4);
    overflow: hidden;
    mask-image: linear-gradient(to bottom, currentColor calc(100% - 2.4em), transparent);
  }
  .release-notes h3 {
    margin: var(--space-md) 0 0;
    color: var(--text-bright);
    font-size: var(--fs-sm);
  }
  .release-notes h3:first-child {
    margin-top: 0;
  }
  .release-notes h4 {
    margin: var(--space-xs) 0 0;
    color: var(--primary);
    font-size: var(--fs-2xs);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .release-notes p {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
    line-height: 1.6;
  }
  .release-notes.full h3 {
    font-size: var(--fs-md);
  }
  .release-notes.full p {
    font-size: var(--fs-sm);
  }
  /* List items carry the app's status square instead of a bullet. */
  .release-notes p.item {
    position: relative;
    padding-left: var(--space-sm);
  }
  .release-notes p.item::before {
    content: "";
    position: absolute;
    left: 0;
    top: 0.7em;
    width: 4px;
    height: 4px;
    background: var(--text-muted);
  }
  .release-notes strong {
    color: var(--text);
  }
  .release-notes code {
    color: var(--text);
    font-family: var(--mono);
  }
  .release-notes pre.release-ascii {
    margin: var(--space-2xs) 0;
    color: var(--text);
    font: 400 var(--fs-2xs) / 1.1 var(--mono);
    white-space: pre;
    overflow-x: auto;
  }
  .release-notes.preview pre.release-ascii {
    --release-ascii-preview-size: calc(var(--fs-2xs) * 0.55);
    font-size: var(--release-ascii-preview-size);
    line-height: 1.05;
    overflow: hidden;
  }

  .support-lead {
    color: var(--text);
  }

  @media (min-width: 68rem) {
    /* On taller viewports (16:10, 3:2, 4:3) keep the hero/carousel row in a
       balanced landscape proportion instead of stretching into tall slivers. */
    .console-bento {
      max-height: min(68dvh, 37vw);
    }
  }

  @media (max-width: 68rem) {
    .console-bento {
      max-height: none;
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: auto minmax(calc(var(--space-xl) * 9), 1fr);
    }
    .bento-cards {
      grid-row: 2;
      grid-column: 1;
    }
    .console-lower {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  @media (min-width: 120rem) {
    .bento-resume {
      min-height: calc(var(--space-xl) * 9);
    }

  }

  /* Large screens (4K, 1440p): the bento keeps a fixed share of the height;
     the lower row, which grows here (console.css), takes the rest. Keep this
     query in step with the one in console.css. */
  @media (min-width: 150rem) and (min-height: 75rem) {
    .console-bento {
      flex: 0 0 63dvh;
      max-height: none;
    }

    .bento-resume-copy b {
      font-size: var(--fs-lg);
    }
  }

  @media (min-width: 68rem) and (max-height: 52rem) {
    .console-bento {
      margin-bottom: var(--space-xs);
    }
  }
</style>
