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
  import { basename } from '../../shared/path.js';
  import { tick, untrack } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import CatalogSourcesSidebar from '../molecules/CatalogSourcesSidebar.svelte';
  import EditDialog from '../molecules/EditDialog.svelte';
  import InfoBox from '../molecules/InfoBox.svelte';
  import ResizablePane from '../molecules/ResizablePane.svelte';
  import SuiteHeader from '../molecules/SuiteHeader.svelte';
  import TrainDropzone from '../molecules/TrainDropzone.svelte';
  import TrainJpgDeclare from '../molecules/TrainJpgDeclare.svelte';
  import TrainJpgProgress from '../molecules/TrainJpgProgress.svelte';
  import TrainJpgRecap from '../molecules/TrainJpgRecap.svelte';
  import TrainProgress from '../molecules/TrainProgress.svelte';
  import TrainSetupBar from '../molecules/TrainSetupBar.svelte';
  import TrainSourceList from '../molecules/TrainSourceList.svelte';
  import { navigateTo } from '../lib/shell-bridge.js';
  import { buildCollectionTree } from '../lib/library/collection-tree.js';
  import { filterFlat, hasFolder } from '../lib/library/folder-tree.js';
  import { openImport } from '../lib/library/library-ingress.svelte.js';
  import { appearance, setSidebarWidth } from '../lib/library/library-appearance.svelte.js';
  import { libraryDrag, startSourceDrag } from '../lib/library/library-dnd.svelte.js';
  import { importCatalogPaths } from '../lib/library/catalog-import.svelte.js';
  import {
    collectionTreeBrowse,
    ensureCollectionTree,
    ensureFolders,
    folderBrowse,
  } from '../lib/library/library-browse.svelte.js';
  import { bumpLibraryData, libraryFilter } from '../lib/library/library-filter.svelte.js';
  import { libraryWorkspace, loadWorkspaces } from '../lib/library/library-workspace.svelte.js';
  import { listen, showToast } from '../lib/library-bridge.js';
  import { operationAction } from '../lib/jobs-bridge.js';
  import { loadRecentOps } from '../lib/jobs-store.svelte.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { coverFromTraining } from '../lib/styles-bridge.js';
  import {
    TRAINING_GENRE_CHOICES,
    confirmGenre,
    coreStore,
    getDeep,
    getStyleName,
    inspectJpgFolder,
    invoke,
    libraryTrainClear,
    libraryTrainFlags,
    libraryTrainIncludeSet,
    libraryTrainSources,
    onTrainData,
    onTrainResult,
    prepareLibraryPlan,
    resolveThumbnail,
    selectFolder,
    setDeep,
    setName,
    setPackDestination,
    setRowGenre,
    setSelfImprove,
    setSubstyleName,
    startTraining,
    t,
    trainFromJpgFolder,
    trainInvitation,
  } from '../lib/train-bridge.js';

  // Folders and collections dropped here (or ticked in the sidebar) with edits
  // each become a substyle. Train builds a new pack or an alter ego's corpus;
  // the resulting style opens in Styles.
  const DEFAULT_GENRE = 'General Photography';
  // Folders and collections a search shows at most, as the library sidebar.
  const SEARCH_CAP = 200;
  const DROP_KEY = 'train:drop';

  let query = $state('');

  let stage = $state('plan');
  let version = $state(0);
  $effect(() => onTrainData(() => (version += 1)));

  const data = $derived.by(() => {
    void version;
    return {
      suggestions: $coreStore.lrcatAdvancedSuggestions || [],
      selectedIds: $coreStore.selectedLrcatAdvancedBatchIds || [],
      substyleNames: $coreStore.trainingSubstyleNames || {},
      genreConfirmed: $coreStore.trainingGenreConfirmed || {},
      thumbnails: $coreStore.trainingPlanThumbnails || {},
      styleName: getStyleName(),
      deep: getDeep(),
      selfImprove: $coreStore.trainingSelfImprove,
      destinationId: $coreStore.trainingPackDestination?.packId || '',
    };
  });

  // Counting edits reads the disks and the plan loads previews, so both run
  // only on Train. The picks are the catalog flags, a light read on open and
  // after each pick, clear or undo.
  let sources = $state([]);
  let counting = $state(false);
  let flags = $state([]);
  const open = $derived($coreStore.currentSection === 'train');

  // Only while Train shows: hidden, it would reload the folder tree, every
  // disk and the workspaces on each library change, from any page.
  $effect(() => {
    void libraryFilter.browseRevision;
    if (!open) return;
    untrack(() => {
      ensureFolders();
      ensureCollectionTree();
      void loadWorkspaces().catch(() => {});
    });
  });

  async function readFlags() {
    try {
      flags = (await libraryTrainFlags()) || [];
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  $effect(() => {
    if (open) untrack(readFlags);
  });

  // The folders and collections of one scene type no trained style covers,
  // with enough photos corrected by hand: one catalog read each time Train
  // opens. Once all are picked as sources it shows no more.
  let invitation = $state(null);
  $effect(() => {
    if (!open) return;
    untrack(() =>
      trainInvitation()
        .then((found) => (invitation = found))
        .catch((error) => showToast(String(error), 'error')),
    );
  });

  const folders = $derived(folderBrowse.data || []);
  const collections = $derived(buildCollectionTree(collectionTreeBrowse.data || []));
  // A search lists the matching folders and collections flat, as Collection's sidebar does.
  const shownFolders = $derived(query.trim() ? filterFlat(folders, query, SEARCH_CAP).matches : folders);
  const shownCollections = $derived(query.trim() ? filterFlat(collections, query, SEARCH_CAP).matches : collections);
  const flagged = $derived(new Set(flags.map((row) => `${row.kind}:${row.key}`)));
  const workspaces = $derived(
    libraryWorkspace.list.map((workspace) => ({
      key: `ws:${workspace.id}`,
      label: workspace.name,
      count: null,
      workspace,
    })),
  );
  const workspaceFlagged = (workspace) => {
    const keys = [
      ...workspace.folders.map((dir) => `folder:${dir}`),
      ...workspace.collections.map((id) => `collection:${id}`),
    ];
    return keys.length > 0 && keys.every((key) => flagged.has(key));
  };
  // Flagged sources as sidebar rows; an unlisted flagged folder gets its own
  // row so it can be unticked. Ancestors are `partial`.
  const flaggedTree = $derived.by(() => {
    const rows = new Map();
    const partial = new Set();
    const walk = (nodes, kind, ancestors) => {
      for (const node of nodes) {
        const id = `${kind}:${kind === 'folder' ? node.path : node.id}`;
        if (flagged.has(id)) {
          rows.set(id, node);
          for (const ancestor of ancestors) partial.add(ancestor);
        }
        walk(node.children || [], kind, [...ancestors, node.key]);
      }
    };
    walk(folders, 'folder', []);
    walk(collections, 'collection', []);
    const found = flags.map((flag) => {
      const id = `${flag.kind}:${flag.key}`;
      const label = flag.kind === 'folder' ? basename(flag.key) : flag.name;
      const node = rows.get(id) ?? {
        key: `train-flag:${id}`,
        label,
        title: flag.key,
        count: null,
        children: [],
        ...(flag.kind === 'folder' ? { path: flag.key } : { id: flag.key }),
      };
      return { kind: flag.kind, key: String(flag.key), node };
    });
    return { found, partial: [...partial] };
  });
  const flaggedNodes = $derived(flaggedTree.found);
  // The sidebar's Picked section: the flagged rows flat, without their subtrees.
  const pickedNodes = $derived(
    flaggedNodes.map((entry) => ({ ...entry.node, children: [], section: entry.kind })),
  );

  // Confirmed clear-all; the backend records it, so System status and Ctrl+Z
  // can undo it.
  let confirmingClear = $state(false);
  let lastClear = $state('');

  async function clearSources() {
    confirmingClear = false;
    try {
      lastClear = await libraryTrainClear();
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      await readFlags();
      bumpLibraryData();
      void loadRecentOps(0);
    }
  }

  async function undoClear() {
    const id = lastClear;
    lastClear = '';
    try {
      await operationAction(id, 'undo');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      await readFlags();
      bumpLibraryData();
      void loadRecentOps(0);
    }
  }

  $effect(() =>
    registerShortcutHandler('train.undo', {
      enabled: () => Boolean(lastClear),
      run: () => void undoClear(),
    }),
  );
  const checkedKeys = $derived([
    ...flaggedNodes.map((entry) => entry.node.key),
    ...workspaces.filter((node) => workspaceFlagged(node.workspace)).map((node) => node.key),
  ]);

  let toggling = false;
  async function setSource(section, node, on) {
    if (toggling) return;
    toggling = true;
    try {
      if (section === 'workspace') {
        for (const dir of node.workspace.folders) await libraryTrainIncludeSet('folder', dir, on);
        for (const id of node.workspace.collections) await libraryTrainIncludeSet('collection', id, on);
      } else {
        await libraryTrainIncludeSet(section, section === 'folder' ? node.path : node.id, on);
      }
      bumpLibraryData();
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      toggling = false;
      await readFlags();
    }
  }

  const invitationShown = $derived(
    invitation && !invitation.sources.every((source) => flagged.has(`${source.kind}:${source.key}`)),
  );
  async function pickInvitation() {
    for (const source of invitation.sources) {
      await setSource(source.kind, source.kind === 'folder' ? { path: source.key } : { id: source.key }, true);
    }
  }

  const toggleSource = (section, node) =>
    setSource(section, node, section === 'workspace' ? !workspaceFlagged(node.workspace) : !checkedKeys.includes(node.key));

  // The alter egos a training can join instead of making a new pack; one
  // pack trains at a time.
  const packs = $derived(
    ($coreStore.availableStyles || [])
      .filter((style) => style.pack_id && style.is_pack_default && !style.is_builtin && !style.is_imported)
      .map((style) => ({ id: style.pack_id, name: style.pack_name || style.name, selfImprove: style.learning !== 'locked' }))
      .filter((pack, index, list) => list.findIndex((other) => other.id === pack.id) === index)
      .sort((left, right) => left.name.localeCompare(right.name)),
  );

  function pickPack(id) {
    const pack = packs.find((candidate) => candidate.id === id);
    setPackDestination(pack?.id || null, pack?.name || null);
    // The box shows whether the pack learns; a new pack learns.
    setSelfImprove(pack ? pack.selfImprove : true);
  }

  async function removeSource(id) {
    const source = sourceRows.find((candidate) => candidate.id === id);
    if (!source) return;
    try {
      await libraryTrainIncludeSet(source.kind, source.key, false);
      bumpLibraryData();
    } catch (error) {
      showToast(String(error), 'error');
    }
    await readFlags();
  }

  // Dropped from the file manager on the drop zone: a catalog opens the choice
  // of its folders and collections; folders already in the catalog join at
  // once, the others open the Import first.
  $effect(() => {
    let unlisten;
    listen('tauri://drag-drop', async (event) => {
      const root = document.getElementById('train-svelte-root');
      if (!root || root.offsetParent === null || stage !== 'plan') return;
      const { paths = [], position } = event?.payload || {};
      const scale = window.devicePixelRatio || 1;
      const zone = position && document.elementFromPoint(position.x / scale, position.y / scale)?.closest?.('[data-dnd-key]');
      if (zone?.dataset.dndKey !== DROP_KEY) return;
      const catalogs = paths.filter((path) => /\.lrcat$/i.test(path));
      if (catalogs.length) {
        await importCatalogPaths(catalogs);
        return;
      }
      const catalogued = (path) => [path, path.replaceAll('\\', '/')].find((variant) => hasFolder(folders, variant));
      const known = paths.map(catalogued).filter(Boolean);
      for (const path of known) await libraryTrainIncludeSet('folder', path, true);
      if (known.length) {
        bumpLibraryData();
        await readFlags();
      }
      const unknown = paths.filter((path) => !catalogued(path));
      if (unknown.length) openImport(unknown);
    }).then((fn) => (unlisten = fn));
    return () => unlisten?.();
  });

  function dragSource(section, event, node) {
    if (section !== 'folder' && section !== 'collection' && section !== 'workspace') return;
    startSourceDrag(event, {
      kind: section === 'folder' ? 'folder' : 'collection',
      label: node.label,
      count: node.count ?? 0,
      prefix: DROP_KEY,
      drop: () => setSource(section, node, true),
    });
  }

  async function importLrcat() {
    const path = await invoke('select_catalog_file').catch(() => null);
    if (path) await importCatalogPaths([path]);
  }

  let jpgPreflight = $state(null);
  let jpgResult = $state(null);
  let jpgError = $state('');

  async function pickJpgFolder() {
    const folder = await selectFolder().catch(() => null);
    if (!folder) return;
    try {
      jpgPreflight = await inspectJpgFolder(folder);
      jpgError = '';
      stage = 'jpg';
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  async function startJpg({ name, genre, note }) {
    stage = 'jpg-run';
    jpgError = '';
    try {
      jpgResult = await trainFromJpgFolder(jpgPreflight.folder, name, genre, note);
      stage = 'jpg-done';
    } catch (error) {
      jpgError = String(error);
    }
  }

  const selectedRows = $derived(data.suggestions.filter((row) => data.selectedIds.includes(row.id)));

  const plan = $derived({
    substyles: selectedRows.map((row) => {
      const genre = row.suggested_genre || DEFAULT_GENRE;
      const confirmed = Boolean(data.genreConfirmed[row.id]);
      return {
        id: row.id,
        name: data.substyleNames[row.id] || row.recommended_style_name || row.label,
        genre,
        confirmed,
        needsConfirm: !confirmed && genre === DEFAULT_GENRE,
        samples: (row.sample_paths || []).slice(0, 4).map((path) => resolveThumbnail(data.thumbnails, path)),
      };
    }),
  });
  // Every flagged source by sidebar name; after counting, with edit count and
  // substyle.
  const sourceRows = $derived(
    flaggedNodes.map((entry) => {
      const source = sources.find((row) => row.kind === entry.kind && String(row.key) === entry.key);
      const substyle = source ? plan.substyles.find((row) => row.id === source.id) : null;
      return {
        id: `${entry.kind}:${entry.key}`,
        kind: entry.kind,
        key: entry.key,
        name: entry.node.label,
        counted: Boolean(source),
        pending: counting && !source,
        total: Number(source?.total || 0).toLocaleString(),
        eligible: Number(source?.eligible || 0).toLocaleString(),
        substyle: substyle || null,
      };
    }),
  );
  const progressThumbs = $derived(
    selectedRows
      .flatMap((row) => (row.sample_paths || []).map((path) => resolveThumbnail(data.thumbnails, path)))
      .filter(Boolean)
      .slice(0, 24),
  );

  let styleName = $state('');
  $effect(() => {
    const seeded = data.styleName;
    untrack(() => {
      if (!styleName.trim()) styleName = seeded;
    });
  });
  const canStart = $derived(stage === 'plan' && !counting && flaggedNodes.length > 0 && Boolean(styleName.trim()));

  // Train counts the flagged sources' edits, builds the plan from them and
  // starts: nothing of it runs before this press.
  async function start() {
    if (!canStart) return;
    counting = true;
    try {
      sources = (await libraryTrainSources()) || [];
      prepareLibraryPlan(sources);
      await tick();
    } catch (error) {
      showToast(String(error), 'error');
      return;
    } finally {
      counting = false;
    }
    if (!selectedRows.length) {
      showToast(t('train.nothingEdited'), 'warning');
      return;
    }
    stage = 'train';
    startTraining();
  }

  // No review step: the finished style opens in Styles, on its card, and the
  // styles that have no cover yet get one of their photos. Over a running
  // progress it waits for the progress to have shown its last step.
  let finished = $state(null);
  function openResult({ styles, result }) {
    const id = styles?.[0]?.id || result?.style_id || result?.id || '';
    finished = null;
    stage = 'plan';
    navigateTo('packs');
    if (id) window.dispatchEvent(new CustomEvent('redlnx:styles-focus', { detail: { id } }));
    const known = $coreStore.availableStyles || [];
    const bare = (styles || []).filter((style) => !known.find((other) => other.id === style.id)?.preview_image_path);
    coverFromTraining(bare).catch((error) => showToast(String(error), 'error'));
  }
  $effect(() =>
    onTrainResult((detail) => {
      if (stage === 'train') finished = detail;
      else openResult(detail);
    }),
  );
</script>

<div class="train-page">
  <SuiteHeader bind:search={query} placeholder={t('train.searchSources')} />

  <div class="train-row">
    <ResizablePane
      width={appearance.sidebarWidth}
      min={appearance.sidebarMin}
      max={appearance.sidebarMax}
      label={t('manualEdit.sidebar.resizeLeft')}
      oninput={(width) => setSidebarWidth(width, { persist: false })}
      oncommit={(width) => setSidebarWidth(width)}
    >
      <CatalogSourcesSidebar
        folders={shownFolders}
        collections={shownCollections}
        {workspaces}
        picked={pickedNodes}
        {checkedKeys}
        partialKeys={flaggedTree.partial}
        oncheck={toggleSource}
        onclear={() => (confirmingClear = true)}
        ondrag={dragSource}
      />
    </ResizablePane>

    <main class="train-main">
      {#if stage === 'jpg' && jpgPreflight}
        <TrainJpgDeclare
          preflight={jpgPreflight}
          onback={() => {
            jpgPreflight = null;
            stage = 'plan';
          }}
          onstart={startJpg}
        />
      {:else if stage === 'jpg-run'}
        <TrainJpgProgress error={jpgError} />
      {:else if stage === 'jpg-done' && jpgResult}
        <TrainJpgRecap
          result={jpgResult}
          onagain={() => {
            jpgResult = null;
            jpgPreflight = null;
            stage = 'plan';
          }}
          onopen={() => navigateTo('packs')}
        />
      {:else if stage === 'train'}
        <TrainProgress
          name={packs.find((pack) => pack.id === data.destinationId)?.name || styleName}
          thumbs={progressThumbs}
          finished={Boolean(finished)}
          onfinish={() => openResult(finished)}
        />
      {:else}
        {#if invitationShown}
          <InfoBox
            variant="b"
            title={t('train.inviteBody', {
              count: invitation.count.toLocaleString(),
              kind: t(`train.deepProgress.scene.${invitation.scene}`),
            })}
            link={t('train.inviteAction')}
            onlink={pickInvitation}
          />
        {/if}
        <TrainDropzone key={DROP_KEY} compact={sourceRows.length > 0} onlrcat={importLrcat} onjpg={pickJpgFolder} />
        {#if sourceRows.length}
          <TrainSourceList
            rows={sourceRows}
            genres={TRAINING_GENRE_CHOICES}
            onrename={setSubstyleName}
            onsetgenre={setRowGenre}
            onconfirmgenre={confirmGenre}
            onremove={removeSource}
          />
          <TrainSetupBar
            name={styleName}
            deep={data.deep}
            selfImprove={data.selfImprove}
            {packs}
            packId={data.destinationId}
            {canStart}
            onname={(value) => {
              styleName = value;
              setName(value);
            }}
            onpack={pickPack}
            ondeep={setDeep}
            onselfimprove={setSelfImprove}
            onstart={start}
          />
        {/if}
      {/if}
    </main>
  </div>
</div>

<EditDialog
  open={confirmingClear}
  compact
  title={t('train.clearTitle', { count: flaggedNodes.length })}
  onclose={() => (confirmingClear = false)}
>
  <p class="train-clear-copy">{t('train.clearBody')}</p>
  {#snippet footer()}
    <Button size="sm" onclick={() => (confirmingClear = false)}>{t('common.cancel')}</Button>
    <Button variant="primary" size="sm" onclick={clearSources}>{t('train.clearAll')}</Button>
  {/snippet}
</EditDialog>

{#if libraryDrag.kind}
  <div class="train-drag-ghost" style:transform={`translate3d(${libraryDrag.x}px, ${libraryDrag.y}px, 0)`}>
    {libraryDrag.label}
  </div>
{/if}

<style>
  /* Collection's frame, as Styles: the bar and the sidebar keep their places
     between the pages. */
  .train-page {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .train-row {
    --resizable-pane-fallback-width: calc(var(--space-xl) * 9);
    display: flex;
    flex: 1;
    gap: var(--space-sm);
    align-items: stretch;
    min-height: 0;
    overflow: hidden;
  }

  .train-main {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-md);
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
  }

  .train-clear-copy {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  /* The dragged source follows the pointer, as in Collection. */
  .train-drag-ghost {
    position: fixed;
    left: var(--space-2xs);
    top: var(--space-2xs);
    z-index: var(--z-modal);
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--primary-border);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
    color: var(--text-bright);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    will-change: transform;
    pointer-events: none;
  }
</style>
