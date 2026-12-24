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
  import { navigateTo, navigateToEdit } from '../lib/shell-bridge.js';
  import HoldButton from '../atoms/HoldButton.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import BatchCompareModal from '../molecules/BatchCompareModal.svelte';
  import CatalogSourcesSidebar from '../molecules/CatalogSourcesSidebar.svelte';
  import EditDialog from '../molecules/EditDialog.svelte';
  import ExportAdvanced from '../molecules/ExportAdvanced.svelte';
  import ExportPhotoPreview from '../molecules/ExportPhotoPreview.svelte';
  import ExportPhotoSelection from '../molecules/ExportPhotoSelection.svelte';
  import ExportQueue from '../molecules/ExportQueue.svelte';
  import MotionOverlay from '../motion/MotionOverlay.svelte';
  import { presets } from '../motion/presets.js';
  import ResizablePane from '../molecules/ResizablePane.svelte';
  import SuiteHeader from '../molecules/SuiteHeader.svelte';
  import StyleCommunityCard from '../molecules/StyleCommunityCard.svelte';
  import AlterEgoExplore from '../molecules/AlterEgoExplore.svelte';
  import StyleEditPanel from '../molecules/StyleEditPanel.svelte';
  import StyleHeroCard from '../molecules/StyleHeroCard.svelte';
  import StyleHistoryPanel from '../molecules/StyleHistoryPanel.svelte';
  import StyleImportModal from '../molecules/StyleImportModal.svelte';
  import StylesSidebar from '../molecules/StylesSidebar.svelte';
  import StyleStats from '../molecules/StyleStats.svelte';
  import { createCatalogSources } from '../lib/catalog-sources.svelte.js';
  import { dndTarget, libraryDrag, startSourceDrag } from '../lib/library/library-dnd.svelte.js';
  import { runStyleBatch, undoStyleBatch } from '../lib/style-batch.js';
  import { adjustedPhotos, applyPhaseLabel, cancelBatchApply, dirname, pickFolder } from '../lib/batch-bridge.js';
  import { bumpLibraryData } from '../lib/library/library-filter.svelte.js';
  import { librarySelection } from '../lib/library/library-selection.svelte.js';
  import { appearance, setSidebarWidth } from '../lib/library/library-appearance.svelte.js';
  import { builtinCover } from '../lib/builtin-covers.js';
  import {
    PERSONAL_STYLE_ID,
    formatGenreSummary,
    loadPersonalStyleDetail,
    loadStyleLearning,
    loadTrainInvitation,
    lockStyle,
    normalizeLearningGroups,
    resetStyleLearning,
    restoreStyleVersion,
    sceneLabel,
    setStyleAutoFlags,
    styleInSmartAuto,
    styleLearningMode,
    styleManualCount,
    styleRecentSummary,
  } from '../lib/alter-ego-bridge.js';
  import {
    basename,
    computeToneBars,
    coreStore,
    createVariant,
    deleteBundles,
    exportStyleAsPack,
    fileSrc,
    isCoverImagePath,
    loadStyleDetail,
    loadStyleSet,
    onStylesData,
    pickAndSetCover,
    pickPhotos,
    refreshStyles,
    renameBundle,
    renderStyleSample,
    sampleInfo,
    renderViewerPreview,
    setCoverFromSet,
    showToast,
    t,
  } from '../lib/styles-bridge.js';

  // Style library: Collection's sidebar (alter egos, community styles), a wide
  // card for the chosen style, Stats / Edit below.
  const TRY_MAX = 10;
  const ZERO_DELTAS = {};

  let version = $state(0);
  $effect(() => onStylesData(() => (version += 1)));
  const packs = $derived.by(() => {
    void version;
    return $coreStore.packs || [];
  });

  let mode = $state('manage');
  let query = $state('');
  let sourceQuery = $state('');
  let selectedKey = $state('');
  let tab = $state('stats');
  let detail = $state(null);
  let invitation = $state(null);
  let personalDetail = $state(null);
  let learningByPack = $state({});
  let historyBusy = $state(false);

  const open = $derived($coreStore.currentSection === 'packs');
  const APPLY_DROP_KEY = 'styles-apply:drop';
  const applyDragArmed = $derived(libraryDrag.kind === 'folder' || libraryDrag.kind === 'collection');
  const sources = createCatalogSources({
    isOpen: () => open && mode === 'apply',
    getQuery: () => sourceQuery,
  });

  function dragSource(section, event, node) {
    if (section !== 'folder' && section !== 'collection' && section !== 'workspace') return;
    startSourceDrag(event, {
      kind: section === 'folder' ? 'folder' : 'collection',
      label: node.label,
      count: node.count ?? 0,
      prefix: APPLY_DROP_KEY,
      drop: () => void sources.chooseScope(section, node),
    });
  }

  // Apply mode state: style, intensity, set-matching, queue and last undoable batch.
  let applyStyleId = $state(null);
  let applyStrength = $state(100);
  let applyUniform = $state(false);
  let applyQueue = $state([]);
  let applyDone = $state(null);
  let applyUndoBusy = $state(false);
  let applyDraining = false;
  let applyJobCount = 0;
  const applyStyle = $derived(
    packs.flatMap((pack) => pack.substyles || []).find((style) => style.id === applyStyleId) || null,
  );
  // Photos of the selection that already have adjustments, read again after each apply.
  let applyAdjusted = $state(0);
  $effect(() => {
    const photos = open && mode === 'apply' ? sources.photoPaths : [];
    void applyDone;
    // The count shown stays until the new one is read: no line that comes and goes.
    if (!photos.length) {
      applyAdjusted = 0;
      return;
    }
    let current = true;
    adjustedPhotos(photos)
      .then((paths) => {
        if (current) applyAdjusted = paths.length;
      })
      .catch((error) => console.warn('adjusted photos not read', error));
    return () => (current = false);
  });

  function setMode(next) {
    if (next === 'apply' && selectedStyle && !selectedStyle.is_imported) {
      applyStyleId = selectedStyle.id;
    }
    mode = next;
  }

  const leadOf = (pack) => pack.substyles.find((style) => style.is_pack_default) || pack.substyles[0];
  const matches = (text) => !query.trim() || String(text || '').toLowerCase().includes(query.trim().toLowerCase());
  const photoCount = (style) => style?.training_info?.photo_count || 0;
  const trained = (pack) => !pack.is_builtin && !pack.is_imported;

  const alterEgoPacks = $derived(packs.filter((pack) => pack.substyles?.length && trained(pack)));
  const communityPacks = $derived(packs.filter((pack) => pack.substyles?.length && !trained(pack)));

  const alterEgoNodes = $derived(
    alterEgoPacks
      .map((pack) => {
        const lead = leadOf(pack);
        const children = pack.substyles
          .filter((style) => style.id !== lead.id && matches(style.name))
          .map((style) => ({ key: `style:${style.id}`, label: style.name, count: photoCount(style), style }));
        return matches(pack.name) || children.length
          ? {
              key: `style:${lead.id}`,
              label: pack.name,
              count: photoCount(lead),
              style: lead,
              children,
            }
          : null;
      })
      .filter(Boolean),
  );
  const communityNodes = $derived(
    communityPacks
      .filter((pack) => matches(pack.name) || pack.substyles.some((style) => matches(style.name)))
      .map((pack) => ({ key: `group:${pack.id}`, label: pack.name, count: null, pack })),
  );

  const packOfStyle = (id) => packs.find((pack) => pack.substyles.some((style) => style.id === id)) || null;
  const isExplore = $derived(selectedKey === 'explore');
  const isPersonalView = $derived(selectedKey === 'personal');
  const selectedStyle = $derived.by(() => {
    if (!selectedKey.startsWith('style:')) return null;
    const id = selectedKey.slice('style:'.length);
    return packOfStyle(id)?.substyles.find((style) => style.id === id) || null;
  });
  const selectedPack = $derived(
    selectedKey.startsWith('group:')
      ? packs.find((pack) => `group:${pack.id}` === selectedKey) || null
      : selectedStyle
        ? packOfStyle(selectedStyle.id)
        : null,
  );
  const selectedLead = $derived(selectedPack ? leadOf(selectedPack) : null);
  const isAlterEgo = $derived(Boolean(selectedPack && trained(selectedPack)));
  const personalStyle = $derived.by(() => ({
    id: PERSONAL_STYLE_ID,
    name: t('styles.personalBase'),
    adjustment_preview: personalDetail?.adjustment_preview || {},
    photographer_edit: personalDetail?.photographer_edit || null,
    shooting_summary: personalDetail?.shooting_summary || null,
    lever_ranges: personalDetail?.lever_ranges || null,
    adaptive_levers: personalDetail?.adaptive_levers || null,
    recent: personalDetail?.recent || null,
    learning: personalDetail?.learning || 'on',
    training_info: personalDetail?.training_info || {
      photo_count: alterEgoPacks.reduce((sum, pack) => sum + photoCount(leadOf(pack)), 0),
    },
  }));
  const activeStyle = $derived(isPersonalView ? personalStyle : selectedStyle);
  const activeDetail = $derived(isPersonalView ? personalDetail : detail);
  // A pack of another photographer's is listed with the trained ones but does not learn.
  const packLearns = $derived(Boolean(isAlterEgo && selectedPack && styleLearningMode(selectedStyle) !== null));
  const hasHistory = $derived(Boolean(isPersonalView || (selectedStyle && packLearns && !selectedStyle.is_builtin)));
  const editable = $derived(Boolean(isPersonalView || (selectedStyle && isAlterEgo && !selectedStyle.is_builtin)));
  const sidebarKey = $derived(
    selectedStyle && selectedPack && !isAlterEgo ? `group:${selectedPack.id}` : selectedKey,
  );

  const learningCounts = $derived.by(() => {
    const counts = {};
    for (const [packId, raw] of Object.entries(learningByPack)) {
      counts[packId] = normalizeLearningGroups(raw).reduce((sum, group) => sum + group.levers.length, 0);
    }
    return counts;
  });

  const alterEgoSummary = $derived.by(() => {
    const leads = alterEgoPacks.map((pack) => leadOf(pack)).filter(Boolean);
    return {
      empty: leads.length === 0,
      totalStyles: leads.length,
      activeAuto: leads.filter((lead) => styleInSmartAuto(lead)).length,
      totalPhotos: leads.reduce((sum, lead) => sum + photoCount(lead), 0),
      totalShifts: alterEgoPacks.reduce((sum, pack) => sum + (learningCounts[pack.id] || 0), 0),
      hasInvitation: Boolean(invitation?.count),
    };
  });
  // The edits no style covers yet, named by their scene: the sidebar offers a style of them.
  const invitationInfo = $derived(
    invitation?.count
      ? { label: invitation.scene ? sceneLabel(invitation.scene, t) : t('styles.otherScenes'), count: Number(invitation.count) }
      : null,
  );

  // A style just trained is shown as soon as the library lists it.
  let pendingFocus = $state('');
  $effect(() => {
    const focus = (event) => {
      if (!event.detail?.id) return;
      mode = 'manage';
      pendingFocus = event.detail.id;
      selectedKey = `style:${pendingFocus}`;
      refreshStyles();
    };
    window.addEventListener('redlnx:styles-focus', focus);
    return () => window.removeEventListener('redlnx:styles-focus', focus);
  });

  // Catalog Batch Edit opens Apply with the handed photos; Import-with-style queues right away.
  $effect(() => {
    const openApply = (event) => {
      const paths = event.detail?.paths;
      if (!Array.isArray(paths) || !paths.length) return;
      if (selectedStyle && !selectedStyle.is_imported) applyStyleId = selectedStyle.id;
      sources.setFiles(paths, event.detail?.label || '');
      mode = 'apply';
    };
    const startApply = (event) => {
      const request = event.detail;
      if (!request?.styleId || !request?.photos?.length) return;
      applyStyleId = request.styleId;
      sources.setFiles(request.photos, '');
      mode = 'apply';
      enqueueStyleJob(request, basename(dirname(request.photos[0])));
    };
    window.addEventListener('redlnx:styles-open-apply', openApply);
    window.addEventListener('redlnx:batch-apply-request', startApply);
    return () => {
      window.removeEventListener('redlnx:styles-open-apply', openApply);
      window.removeEventListener('redlnx:batch-apply-request', startApply);
    };
  });

  const updateApplyJob = (id, patch) =>
    (applyQueue = applyQueue.map((job) => (job.id === id ? { ...job, ...patch } : job)));
  const applyCancelling = (id) => Boolean(applyQueue.find((job) => job.id === id)?.cancelling);
  // The apply running now: its banner plays the transfer scene as a training does.
  const applyRunning = $derived(applyQueue.find((job) => job.status === 'styling') || null);

  function enqueueStyleJob(style, label) {
    applyQueue = [
      ...applyQueue,
      {
        id: ++applyJobCount,
        label,
        count: style.photos.length,
        total: style.photos.length,
        formats: t('post.exportModeAlterEgo'),
        status: 'queued',
        completed: 0,
        failed: 0,
        paused: false,
        error: '',
        applyOnly: true,
        style,
      },
    ];
    void drainApplyQueue();
  }

  function enqueueApply() {
    if (!sources.photoPaths.length || !applyStyle) return;
    enqueueStyleJob(
      {
        styleId: applyStyle.id,
        styleName: applyStyle.name,
        photos: [...sources.photoPaths],
        intensity: applyStrength,
        uniform: applyUniform,
      },
      sources.sourceLabel,
    );
  }

  async function runApplyJob(job) {
    const startedAt = Date.now();
    try {
      updateApplyJob(job.id, { status: 'styling', completed: 0 });
      // The photo being read changes many times a second; its preview, once a second.
      let shownAt = 0;
      const { report } = await runStyleBatch(job.style, {
        onprogress: (progress) => {
          const patch = {
            completed: Number(progress.completed || 0),
            total: Number(progress.total || job.total || 0),
            phase: progress.phase || null,
          };
          if (Date.now() - shownAt >= 1000) {
            shownAt = Date.now();
            patch.current = progress.current || null;
          }
          updateApplyJob(job.id, patch);
        },
        cancelled: () => applyCancelling(job.id),
      });
      applyDone = {
        report,
        styleName: job.style.styleName || '',
        style: packs.flatMap((pack) => pack.substyles || []).find((style) => style.id === job.style.styleId) || null,
        firstPath: job.style.photos[0] || null,
        seconds: Math.round((Date.now() - startedAt) / 1000),
      };
      bumpLibraryData();
      updateApplyJob(job.id, { status: 'done', completed: Number(report?.applied || 0), current: null });
    } catch (error) {
      if (applyCancelling(job.id)) {
        updateApplyJob(job.id, { status: 'cancelled', current: null });
        return;
      }
      showToast(String(error), 'error');
      updateApplyJob(job.id, { status: 'failed', error: String(error), current: null });
    }
  }

  async function drainApplyQueue() {
    if (applyDraining) return;
    applyDraining = true;
    try {
      for (let job = applyQueue.find((item) => item.status === 'queued'); job; job = applyQueue.find((item) => item.status === 'queued')) {
        await runApplyJob(job);
      }
    } finally {
      applyDraining = false;
    }
  }

  async function cancelApplyJob(job) {
    if (job.status === 'queued') {
      applyQueue = applyQueue.filter((item) => item.id !== job.id);
      return;
    }
    updateApplyJob(job.id, { cancelling: true });
    if (job.status === 'styling') {
      await cancelBatchApply().catch((error) => showToast(String(error), 'error'));
    }
  }

  async function undoApply() {
    if (!applyDone?.report?.batch_id || applyUndoBusy) return;
    applyUndoBusy = true;
    try {
      const outcome = await undoStyleBatch(applyDone.report.batch_id);
      if (!outcome.skipped.length) {
        bumpLibraryData();
        applyDone = null;
      }
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      applyUndoBusy = false;
    }
  }
  $effect(() => {
    if (selectedStyle?.id === pendingFocus) pendingFocus = '';
  });

  // Something is always open: the first alter ego, else the community.
  $effect(() => {
    if (isExplore || isPersonalView || selectedStyle || selectedPack || pendingFocus) return;
    const first = alterEgoPacks[0];
    if (first) selectedKey = `style:${leadOf(first).id}`;
    else if (communityPacks[0]) selectedKey = `group:${communityPacks[0].id}`;
  });

  // A trained profile is megabytes of samples: fetched once per style the
  // page shows, not at startup nor on every refresh of the list.
  const detailId = $derived(open && mode === 'manage' && !isPersonalView ? (selectedStyle?.id ?? '') : '');
  let detailNonce = $state(0);
  $effect(() => {
    const id = detailId;
    void detailNonce;
    detail = null;
    if (!id) return;
    let current = true;
    loadStyleDetail(id)
      .then((full) => current && (detail = full))
      .catch(() => {});
    return () => (current = false);
  });

  $effect(() => {
    if (tab === 'edit' && !editable) tab = 'stats';
    if (tab === 'history' && !hasHistory) tab = 'stats';
  });

  async function reloadPersonal() {
    personalDetail = await loadPersonalStyleDetail();
  }

  async function reloadLearning(packId) {
    if (!packId) return;
    const data = await loadStyleLearning(packId);
    learningByPack = { ...learningByPack, [packId]: data };
  }

  $effect(() => {
    void version;
    if (!open || mode !== 'manage') return;
    let current = true;
    loadTrainInvitation()
      .then((data) => {
        if (current) invitation = data;
      })
      .catch((error) => showToast(String(error), 'error'));
    const learningIds = alterEgoPacks.filter((pack) => leadOf(pack).learning).map((pack) => pack.id);
    const personal = isPersonalView || isExplore || alterEgoPacks.length > 0 ? loadPersonalStyleDetail() : null;
    Promise.resolve(personal)
      .then((data) => {
        if (current && personal) personalDetail = data;
        const ids = data ? [...learningIds, PERSONAL_STYLE_ID] : learningIds;
        return Promise.all(ids.map(async (id) => [id, await loadStyleLearning(id)]));
      })
      .then((entries) => {
        if (current) learningByPack = Object.fromEntries(entries);
      })
      .catch((error) => showToast(String(error), 'error'));
    return () => (current = false);
  });

  const activeLearningPackId = $derived(
    isPersonalView ? PERSONAL_STYLE_ID : isAlterEgo && selectedPack ? selectedPack.id : '',
  );
  const activeLearning = $derived(activeLearningPackId ? learningByPack[activeLearningPackId] || null : null);

  function openStyle(styleId, nextTab = 'stats') {
    if (!styleId) return;
    selectedKey = `style:${styleId}`;
    tab = nextTab;
  }

  function openPersonal(nextTab = 'stats') {
    selectedKey = 'personal';
    tab = nextTab;
  }

  function openNodeEdit(node) {
    if (node?.style?.id) openStyle(node.style.id, 'edit');
  }

  async function runHistoryAction(action, toastMessage, packId) {
    if (historyBusy) return;
    historyBusy = true;
    try {
      await action();
      if (packId === PERSONAL_STYLE_ID) await reloadPersonal();
      if (packId) await reloadLearning(packId);
      detailNonce += 1;
      if (toastMessage) showToast(toastMessage, 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      historyBusy = false;
    }
  }

  function handleToggleAuto(packId, inSmartAuto) {
    void runHistoryAction(() => setStyleAutoFlags(packId, { inSmartAuto }), '', packId);
  }

  function handleToggleLearning(packId, name, learning) {
    const key = learning === 'locked' ? 'styles.historyLockedToast' : 'styles.historyResumedToast';
    void runHistoryAction(
      () => setStyleAutoFlags(packId, { learning }),
      t(key, { name }),
      packId,
    );
  }

  function handleLockStyle(packId, name) {
    void runHistoryAction(
      () => lockStyle(packId),
      t('styles.historyLockedToast', { name }),
      packId,
    );
  }

  function handleClearShifts(packId, name, levers = null) {
    void runHistoryAction(
      () => resetStyleLearning(packId, levers),
      t('styles.historyClearedToast', { name }),
      packId,
    );
  }

  function handleRestoreVersion(packId, name, versionObj) {
    if (!versionObj?.id) return;
    void runHistoryAction(
      () => restoreStyleVersion(packId, versionObj.id),
      t('styles.historyRestored', { name, label: versionObj.label || versionObj.id }),
      packId,
    );
  }

  function select(node) {
    selectedKey = node.key;
  }

  const coverPath = (style) => {
    if (!style) return null;
    if (isCoverImagePath(style.preview_image_path)) return style.preview_image_path;
    const local = $coreStore.styleCovers?.[style.id];
    return isCoverImagePath(local) ? local : null;
  };
  const coverOf = (style, fallback = null) =>
    builtinCover(style)?.src ?? fileSrc(coverPath(style) || (fallback ? coverPath(fallback) : null));
  const personalCovers = $derived(
    alterEgoPacks
      .map((pack) => coverOf(leadOf(pack)))
      .filter(Boolean)
      .slice(0, 4),
  );
  const personalHeroCover = $derived(
    isCoverImagePath(personalDetail?.preview_image_path) ? fileSrc(personalDetail.preview_image_path) : null,
  );

  // Where each cover sits in the hero, by cover file. The style profile has no
  // field for it, so it stays with this install's UI state.
  const COVER_POSITIONS_KEY = 'redlnx.styles.coverPositions';
  let coverPositions = $state(readCoverPositions());
  function readCoverPositions() {
    try {
      return JSON.parse(localStorage.getItem(COVER_POSITIONS_KEY) || '{}');
    } catch {
      return {};
    }
  }
  function setCoverPosition(cover, position) {
    coverPositions = { ...coverPositions, [cover]: position };
    localStorage.setItem(COVER_POSITIONS_KEY, JSON.stringify(coverPositions));
  }

  // Choose from set: the photos the style was trained on, `photos` null while
  // they load. A photo whose thumbnail cannot be read leaves the grid.
  let coverSet = $state(null);
  let coverSetBusy = $state(false);
  async function openCoverSet(style) {
    coverSet = { styleId: style.id, photos: null };
    try {
      const photos = await loadStyleSet(style.id);
      if (coverSet?.styleId === style.id) coverSet.photos = photos;
    } catch (error) {
      coverSet = null;
      showToast(String(error), 'error');
    }
  }
  function dropFromSet(path) {
    if (coverSet?.photos) coverSet.photos = coverSet.photos.filter((photo) => photo.path !== path);
  }
  async function chooseFromSet(photo) {
    if (coverSetBusy) return;
    coverSetBusy = true;
    try {
      await setCoverFromSet(coverSet.styleId, photo);
      coverSet = null;
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      coverSetBusy = false;
    }
  }
  const authorOf = (pack, style) =>
    pack?.is_builtin ? 'RedLnx' : style?.provenance_label || t('styles.importedCreator');

  const hero = $derived.by(() => {
    if (isPersonalView) {
      const photos = photoCount(personalStyle);
      return {
        name: t('styles.personalBase'),
        meta: t('styles.personalBaseMeta'),
        parent: '',
        stats: [
          { key: 'from', value: String(alterEgoPacks.length), label: t('styles.statsFromStyles') },
          photos && { key: 'photos', value: photos.toLocaleString(), label: t('styles.statsPhotos') },
          { key: 'light', value: t('styles.classicAuto'), label: t('styles.statsLightEngine') },
        ].filter(Boolean),
      };
    }
    if (!selectedStyle) return null;
    const isLead = selectedStyle.id === selectedLead?.id;
    const current = detail || selectedStyle;
    const photos = photoCount(selectedStyle);
    const manualCount = styleManualCount(current);
    const recent = styleRecentSummary(current);
    return {
      name: isAlterEgo && isLead ? selectedPack.name : selectedStyle.name,
      meta: isAlterEgo ? formatGenreSummary(current, t, 2) : authorOf(selectedPack, selectedStyle),
      parent: isAlterEgo && !isLead ? selectedPack.name : '',
      stats: isAlterEgo
        ? [
            photos && { key: 'photos', value: photos.toLocaleString(), label: t('styles.statsPhotos') },
            manualCount > 0 && { key: 'applied', value: manualCount.toLocaleString(), label: t('styles.statsApplied') },
            recent.photos > 0
              ? {
                  key: 'recent',
                  value: t('styles.statsRecentValue', { photos: recent.photos, sets: recent.sets }),
                  label: t('styles.statsRecent'),
                }
              : selectedStyle.created_at && {
                  key: 'trained',
                  value: new Date(selectedStyle.created_at).toLocaleDateString(),
                  label: t('styles.statsTrained'),
                },
          ].filter(Boolean)
        : [
            photos && { key: 'photos', value: photos.toLocaleString(), label: t('styles.statsPhotos') },
            selectedStyle.created_at && {
              key: 'trained',
              value: new Date(selectedStyle.created_at).toLocaleDateString(),
              label: t('styles.statsTrained'),
            },
          ].filter(Boolean),
    };
  });

  // Try: the photos selected in Collection, else picked from disk.
  async function tryPhotos() {
    const selected = Object.values(librarySelection.assets)
      .map((asset) => asset.path)
      .filter(Boolean);
    if (selected.length) return [...new Set(selected)];
    const picked = await pickPhotos().catch(() => []);
    return Array.isArray(picked) ? picked : [];
  }

  let trial = $state(null);
  async function tryStyle(style) {
    const photos = (await tryPhotos()).slice(0, TRY_MAX);
    if (!photos.length) return;
    trial = { style, photos, index: 0, strength: 100, before: null, after: null, pending: true, error: '' };
    void renderTrial();
  }

  // The first photo of an apply, open in the develop.
  function openApplied(path) {
    window.dispatchEvent(new CustomEvent('redlnx:develop-photo', { detail: { path } }));
    navigateToEdit();
  }

  function openApplyCompare(index = 0) {
    if (!sources.photoPaths.length || !applyStyle) return;
    trial = {
      style: applyStyle,
      photos: [...sources.photoPaths],
      index,
      strength: applyStrength,
      before: null,
      after: null,
      pending: true,
      error: '',
    };
    void renderTrial();
  }

  async function renderTrial() {
    if (!trial) return;
    const { style, photos, index, strength } = trial;
    const path = photos[index];
    const stale = () => trial?.style !== style || trial?.photos !== photos || trial?.index !== index;
    trial = { ...trial, before: null, after: null, pending: true, error: '' };
    const [before] = await renderViewerPreview([path]).catch(() => []);
    if (stale()) return;
    trial = { ...trial, before: before?.url || null };
    try {
      const after = await renderStyleSample(path, style, strength);
      if (!stale()) trial = { ...trial, after: after?.src || null, adjustments: after?.adjustments || null, pending: false };
    } catch (error) {
      if (!stale()) trial = { ...trial, pending: false, error: String(error) };
    }
  }

  function stepTrial(delta) {
    if (!trial) return;
    const index = Math.min(trial.photos.length - 1, Math.max(0, trial.index + delta));
    if (index === trial.index) return;
    trial = { ...trial, index };
    void renderTrial();
  }

  let importOpen = $state(false);

  let renameTarget = $state(null);
  let renameValue = $state('');
  let renameError = $state('');
  let renameBusy = $state(false);
  let deleteTarget = $state(null);
  let deleteBusy = $state(false);
  let exportBusy = $state(false);

  async function confirmRename() {
    const name = renameValue.trim();
    if (!renameTarget || !name || name === renameTarget.name) {
      renameTarget = null;
      return;
    }
    renameBusy = true;
    renameError = '';
    try {
      await renameBundle(renameTarget.id, name);
      renameTarget = null;
    } catch (error) {
      renameError = String(error);
    } finally {
      renameBusy = false;
    }
  }

  async function duplicate(style) {
    try {
      const copy = await createVariant({
        styleId: style.id,
        variantName: t('styles.duplicateName', { name: style.name }),
        previewImagePath: coverPath(style),
        deltas: ZERO_DELTAS,
      });
      if (copy?.id) selectedKey = `style:${copy.id}`;
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  async function exportStyle(style) {
    if (!style || exportBusy) return false;
    exportBusy = true;
    try {
      const archive = await exportStyleAsPack(style.id);
      if (archive) showToast(t('styles.exportPackDone', { path: archive }), 'success');
      return Boolean(archive);
    } catch (error) {
      showToast(String(error), 'error');
      return false;
    } finally {
      exportBusy = false;
    }
  }

  async function confirmDelete() {
    if (!deleteTarget || deleteBusy) return;
    deleteBusy = true;
    try {
      await deleteBundles(deleteTarget.ids);
      if (deleteTarget.ids.some((id) => selectedKey === `style:${id}`)) selectedKey = '';
      deleteTarget = null;
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      deleteBusy = false;
    }
  }

  function startRename(style) {
    renameTarget = style;
    renameValue = style.name;
    renameError = '';
  }

  // The row of an alter ego stands for the whole pack: deleting it removes
  // every substyle, or the pack would come back under its next one.
  function deletion(style) {
    const pack = packOfStyle(style.id);
    const whole = pack && trained(pack) && leadOf(pack).id === style.id;
    return {
      ...style,
      name: whole ? pack.name : style.name,
      ids: whole ? pack.substyles.map((substyle) => substyle.id) : [style.id],
    };
  }

  function styleRows(style) {
    if (!style || style.is_builtin) return [];
    if (style.is_imported) {
      return [
        [
          { id: 'rename', icon: 'rename', label: t('catalog.collectionsRename'), onselect: () => startRename(style) },
          { id: 'delete', icon: 'remove', label: t('styles.deleteStyle'), onselect: () => (deleteTarget = deletion(style)) },
        ],
      ];
    }
    return [
      [
        { id: 'rename', icon: 'rename', label: t('styles.renameStyle'), onselect: () => startRename(style) },
        { id: 'duplicate', icon: 'copy', label: t('styles.duplicate'), onselect: () => duplicate(style) },
        { id: 'cover', icon: 'cover', label: t('styles.setCover'), onselect: () => pickAndSetCover(style.id) },
      ],
      [{ id: 'delete', icon: 'remove', label: t('styles.deleteStyle'), onselect: () => (deleteTarget = deletion(style)) }],
    ];
  }
</script>

<div class="styles-page">
  <SuiteHeader
    bind:search={() => (mode === 'apply' ? sourceQuery : query), (value) => {
      if (mode === 'apply') sourceQuery = value;
      else query = value;
    }}
    placeholder={mode === 'apply' ? t('post.exportSearchSources') : t('styles.sidebarSearch')}
  >
    {#snippet views()}
      <div class="styles-views" role="group">
        <Button
          size="sm"
          variant="ghost"
          selected={mode === 'manage'}
          aria-pressed={mode === 'manage'}
          onclick={() => setMode('manage')}
        >
          <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
            <rect x="2" y="2" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.3" />
            <rect x="9" y="2" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.3" />
            <rect x="2" y="9" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.3" />
            <rect x="9" y="9" width="5" height="5" rx="0.7" fill="none" stroke="currentColor" stroke-width="1.3" />
          </svg>
          <span>{t('styles.modeManage')}</span>
        </Button>
        <Button
          size="sm"
          variant="ghost"
          selected={mode === 'apply'}
          aria-pressed={mode === 'apply'}
          onclick={() => setMode('apply')}
        >
          <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
            <path d="M8 2.5 14 5.5 8 8.5 2 5.5Z M2 8.5l6 3 6-3 M2 11.5l6 3 6-3" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span>{t('styles.modeApply')}</span>
        </Button>
      </div>
    {/snippet}
    {#snippet tools()}
      {#if mode === 'manage'}
        <span class="suite-header-divider" aria-hidden="true"></span>
        <Button size="sm" variant="ghost" onclick={() => (importOpen = true)}>
          <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
            <path d="M8 2.5v8M4.5 7 8 10.5 11.5 7M3 13.5h10" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span>{t('styles.fabImport')}</span>
        </Button>
        <Button
          size="sm"
          variant="ghost"
          disabled={!selectedStyle || !isAlterEgo || exportBusy}
          onclick={() => exportStyle(selectedStyle)}
        >
          <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
            <path d="M8 10V2.5M4.5 6 8 2.5 11.5 6M3 9.5v3a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1v-3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span>{t('nav.export')}</span>
        </Button>
        <span class="suite-header-divider" aria-hidden="true"></span>
        <Button size="sm" variant="ghost" disabled={isExplore || !activeStyle} selected={!isExplore && tab === 'stats'} aria-pressed={!isExplore && tab === 'stats'} onclick={() => (tab = 'stats')}>
          <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
            <path d="M3 13V8M8 13V3M13 13V6" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
          </svg>
          <span>{t('styles.tabStats')}</span>
        </Button>
        <Button size="sm" variant="ghost" disabled={isExplore || !hasHistory} selected={!isExplore && tab === 'history' && hasHistory} aria-pressed={!isExplore && tab === 'history' && hasHistory} onclick={() => (tab = 'history')}>
          <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
            <circle cx="8" cy="8" r="5.5" fill="none" stroke="currentColor" stroke-width="1.3" />
            <path d="M8 5v3.2l2.2 1.4" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span>{t('styles.tabHistory')}</span>
        </Button>
        <Button size="sm" variant="ghost" disabled={isExplore || !editable} selected={!isExplore && tab === 'edit' && editable} aria-pressed={!isExplore && tab === 'edit' && editable} onclick={() => (tab = 'edit')}>
          <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
            <path d="M2 4h2.6M7.4 4H14M2 8h6.6M11.4 8H14M2 12h1.6M6.4 12H14" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
            <circle cx="6" cy="4" r="1.4" fill="none" stroke="currentColor" stroke-width="1.3" />
            <circle cx="10" cy="8" r="1.4" fill="none" stroke="currentColor" stroke-width="1.3" />
            <circle cx="5" cy="12" r="1.4" fill="none" stroke="currentColor" stroke-width="1.3" />
          </svg>
          <span>{t('styles.tabEdit')}</span>
        </Button>
      {/if}
    {/snippet}
  </SuiteHeader>

  <div class="styles-row">
    <ResizablePane
      width={appearance.sidebarWidth}
      min={appearance.sidebarMin}
      max={appearance.sidebarMax}
      label={t('manualEdit.sidebar.resizeLeft')}
      oninput={(width) => setSidebarWidth(width, { persist: false })}
      oncommit={(width) => setSidebarWidth(width)}
    >
      {#if mode === 'apply'}
        <CatalogSourcesSidebar
          folders={sources.folders}
          collections={sources.collections}
          workspaces={sources.workspaces}
          recent={sources.latest}
          selectedKey={sources.scope?.key || ''}
          onselect={sources.chooseScope}
          ondrag={dragSource}
        />
      {:else}
        <StylesSidebar
          alterEgo={alterEgoNodes}
          community={communityNodes}
          selectedKey={sidebarKey}
          onselect={select}
          contextRows={(node) => styleRows(node.style)}
          ontrain={alterEgoPacks.length ? null : () => navigateTo('train')}
          {alterEgoSummary}
          exploreSelected={isExplore}
          onexplore={() => (selectedKey = 'explore')}
          showPersonal={alterEgoPacks.length > 0}
          personalSelected={isPersonalView}
          onpersonal={() => openPersonal('stats')}
          oneditstyle={openNodeEdit}
          oneditpersonal={() => openPersonal('edit')}
          invitation={invitationInfo}
          oninvite={() => navigateTo('train')}
        />
      {/if}
    </ResizablePane>

    <main class="styles-main">
      {#if mode === 'apply'}
        <section class="styles-apply">
          {#if applyRunning}
            <StyleHeroCard
              name={applyRunning.style.styleName}
              meta={[applyPhaseLabel(applyRunning.phase), applyRunning.label].filter(Boolean).join(', ')}
              stats={[{ label: t('train.progressPhotos'), value: `${applyRunning.completed || 0}/${applyRunning.total}` }]}
            >
              {#snippet backdrop()}
                <MotionOverlay effect={presets.xferteleport.effectId} settings={presets.xferteleport.settings} />
              {/snippet}
            </StyleHeroCard>
          {:else if applyDone}
            <StyleHeroCard
              name={applyDone.styleName}
              meta={t('styles.applyDoneMeta', { count: applyDone.report.applied })}
              cover={applyDone.style ? coverOf(applyDone.style) : null}
              stats={[
                { label: t('train.progressPhotos'), value: String(applyDone.report.applied) },
                { label: t('styles.applyDoneTime'), value: `${Math.floor(applyDone.seconds / 60)}:${String(applyDone.seconds % 60).padStart(2, '0')}` },
                ...(applyDone.report.failed ? [{ label: t('styles.applyDoneFailed'), value: String(applyDone.report.failed) }] : []),
              ]}
            >
              {#snippet actions()}
                <Button size="sm" variant="primary" disabled={!applyDone.firstPath} onclick={() => openApplied(applyDone.firstPath)}>{t('styles.applyDoneEdit')}</Button>
                <Button size="sm" variant="ghost" disabled={applyUndoBusy} onclick={undoApply}>{t('post.exportUndo')}</Button>
              {/snippet}
            </StyleHeroCard>
          {/if}
          {#if applyQueue.length}
            <ExportQueue
              jobs={applyQueue}
              scene={false}
              oncancel={cancelApplyJob}
              ondismiss={(job) => (applyQueue = applyQueue.filter((item) => item.id !== job.id))}
            />
          {/if}
          <div
            class="styles-apply-drop"
            class:armed={applyDragArmed}
            class:over={libraryDrag.overKey === APPLY_DROP_KEY}
            use:dndTarget={{ key: APPLY_DROP_KEY, label: t('post.loadDrop') }}
          >
            <span>{t('post.loadDrop')}</span>
            <Button size="sm" variant="ghost" onclick={pickFolder}>{t('workbench.browse')}</Button>
          </div>
          {#if sources.loading}
            <p class="styles-apply-loading">{t('common.working')}</p>
          {/if}
          <div class="styles-apply-card">
            <ExportPhotoSelection
              photos={sources.fromFiles ? sources.photoPaths : sources.photos}
              label={t('post.exportDialogSelection', { count: sources.photoPaths.length })}
              tr={t}
            />
            <ExportAdvanced
              apply
              {packs}
              bind:styleId={applyStyleId}
              bind:strength={applyStrength}
              bind:uniform={applyUniform}
              oncompare={() => openApplyCompare(0)}
            >
              {#snippet action()}
                {#if applyAdjusted}
                  <span class="styles-apply-adjusted">
                    {t('post.exportApplyAdjusted', { count: applyAdjusted, total: sources.photoPaths.length })}
                  </span>
                {/if}
                <Button variant="primary" disabled={!applyStyle || !sources.photoPaths.length} onclick={enqueueApply}>
                  {applyAdjusted ? t('post.exportApplyOverwrite') : t('post.exportApplyAction')}
                </Button>
              {/snippet}
            </ExportAdvanced>
          </div>
        </section>
      {:else if isExplore}
        <AlterEgoExplore
          packs={alterEgoPacks}
          {learningCounts}
          personal={personalDetail}
          {invitation}
          coverOf={(style) => coverOf(style)}
          onopenstyle={(styleId) => openStyle(styleId, 'stats')}
          oneditstyle={(styleId) => openStyle(styleId, 'edit')}
          onopenpersonal={() => openPersonal('stats')}
          oneditpersonal={() => openPersonal('edit')}
          ontoggleauto={handleToggleAuto}
          ontogglelearning={(packId, learning) => {
            const pack = alterEgoPacks.find((item) => item.id === packId);
            handleToggleLearning(packId, pack?.name || '', learning);
          }}
          ontrain={() => navigateTo('train')}
        />
      {:else if activeStyle && hero}
        {@const cover = isPersonalView ? personalHeroCover : coverOf(selectedStyle, selectedLead)}
        {@const bundled = isPersonalView ? null : builtinCover(selectedStyle)}
        {@const coverFile = cover?.split('?')[0]}
        {@const inAuto = isAlterEgo ? styleInSmartAuto(activeStyle) : true}
        {@const locked = styleLearningMode(activeStyle) === 'locked'}
        {@const shiftsCount = activeLearningPackId ? learningCounts[activeLearningPackId] || 0 : 0}
        <StyleHeroCard
          name={hero.name}
          meta={hero.meta}
          {cover}
          backdrop={isPersonalView && !personalHeroCover && personalCovers.length ? personalBackdrop : undefined}
          position={coverFile ? (coverPositions[coverFile] ?? bundled?.position) : undefined}
          credit={bundled?.credit}
          parent={hero.parent}
          stats={hero.stats}
          onparent={() => (selectedKey = `style:${selectedLead.id}`)}
          onrename={isPersonalView || selectedStyle?.is_builtin || selectedStyle?.is_imported ? null : () => startRename(selectedStyle)}
          onchoose={isPersonalView || selectedStyle?.is_builtin || selectedStyle?.is_imported ? null : () => openCoverSet(selectedStyle)}
          onupload={isPersonalView || selectedStyle?.is_builtin || selectedStyle?.is_imported ? null : () => pickAndSetCover(selectedStyle.id)}
          onposition={(position) => coverFile && setCoverPosition(coverFile, position)}
        >
          {#snippet badges()}
            {#if packLearns && !isPersonalView}
              <button
                type="button"
                class="hero-nav-pill"
                class:is-on={inAuto}
                disabled={historyBusy}
                aria-pressed={inAuto}
                onclick={() => handleToggleAuto(selectedPack.id, !inAuto)}
              >
                <svg class="hero-pill-dial" viewBox="0 0 16 16" aria-hidden="true">
                  <path d="M4.1 11.9a5.5 5.5 0 1 1 7.8 0" />
                  <path d="M8 8 11.1 4.9" />
                  <circle cx="8" cy="8" r="1.2" fill="currentColor" stroke="none" />
                </svg>
                <span>{inAuto ? t('styles.autoOn') : t('styles.autoOff')}</span>
              </button>
              <button
                type="button"
                class="hero-nav-pill"
                class:is-learning={!locked}
                class:is-locked={locked}
                onclick={() => (tab = 'history')}
              >
                <span class="hero-pill-dot" aria-hidden="true"></span>
                <span>
                  {locked ? t('styles.locked') : shiftsCount > 0 ? t('styles.shiftsCount', { count: shiftsCount }) : t('styles.learning')}
                </span>
              </button>
            {/if}
          {/snippet}
        </StyleHeroCard>
        {#if tab === 'edit' && editable}
          <StyleEditPanel
            style={activeStyle}
            detail={activeDetail}
            isPersonal={isPersonalView}
            {inAuto}
            {locked}
            ontoggleauto={packLearns && !isPersonalView ? (next) => handleToggleAuto(selectedPack.id, next) : null}
            ontogglelearning={packLearns && !isPersonalView ? (next) => handleToggleLearning(selectedPack.id, hero.name, next) : null}
            onsaved={isPersonalView ? () => reloadPersonal().catch((error) => showToast(String(error), 'error')) : null}
          />
        {:else if tab === 'history' && hasHistory}
          <StyleHistoryPanel
            style={activeStyle}
            detail={activeDetail}
            learning={activeLearning}
            isPersonal={isPersonalView}
            busy={historyBusy}
            onlock={isAlterEgo && selectedPack ? () => handleLockStyle(selectedPack.id, hero.name) : null}
            onresume={isAlterEgo && selectedPack ? () => handleToggleLearning(selectedPack.id, hero.name, 'on') : null}
            onclearshifts={() => handleClearShifts(activeLearningPackId, hero.name)}
            onclearlever={(lever) => handleClearShifts(activeLearningPackId, hero.name, [lever])}
            onrestoreversion={(versionObj) => selectedPack && handleRestoreVersion(selectedPack.id, hero.name, versionObj)}
          />
        {:else}
          <StyleStats
            style={activeStyle}
            detail={activeDetail}
            isPersonal={isPersonalView}
            {editable}
            onedit={editable ? () => (tab = 'edit') : null}
          />
        {/if}
      {:else if selectedPack}
        <div class="styles-community">
          {#each selectedPack.substyles.filter((style) => matches(style.name) || matches(selectedPack.name)) as style (style.id)}
            <StyleCommunityCard
              name={style.name}
              author={authorOf(selectedPack, style)}
              cover={builtinCover(style)?.src ?? fileSrc(coverPath(style))}
              onselect={() => (selectedKey = `style:${style.id}`)}
              ontry={() => tryStyle(style)}
              contextRows={() => styleRows(style)}
            />
          {/each}
        </div>
      {:else}
        <div class="styles-empty">
          <h3>{t('styles.emptyTitle')}</h3>
          <p>{t('styles.emptyHint')}</p>
        </div>
      {/if}
    </main>
  </div>
</div>

{#snippet personalBackdrop()}
  <span class="personal-collage">
    {#each personalCovers as src (src)}
      <img {src} alt="" draggable="false" />
    {/each}
  </span>
{/snippet}

<StyleImportModal open={importOpen} onclose={() => (importOpen = false)} />

<EditDialog
  open={Boolean(renameTarget)}
  compact
  title={renameTarget?.is_imported ? renameTarget.name : t('styles.renameStyle')}
  onclose={() => (renameTarget = null)}
>
  <label class="styles-field">
    {#if !renameTarget?.is_imported}<span>{t('styles.renameNewName')}</span>{/if}
    <input
      type="text"
      bind:value={renameValue}
      placeholder={renameTarget?.is_imported ? '' : t('styles.renamePlaceholder')}
      aria-label={t('styles.renameNewName')}
    />
  </label>
  {#if renameError}<p class="styles-error">{renameError}</p>{/if}
  {#snippet footer()}
    {#if renameTarget?.is_imported}
      <Button variant="primary" size="sm" disabled={renameBusy} onclick={confirmRename}>{t('catalog.collectionsRename')}</Button>
    {:else}
      <Button size="sm" onclick={() => (renameTarget = null)}>{t('styles.cancel')}</Button>
      <Button variant="primary" size="sm" disabled={renameBusy} onclick={confirmRename}>{t('styles.save')}</Button>
    {/if}
  {/snippet}
</EditDialog>

<EditDialog open={Boolean(coverSet)} wide title={t('styles.coverChoose')} onclose={() => (coverSet = null)}>
  {#if !coverSet?.photos}
    <Spinner size="var(--space-xl)" label={t('common.loading')} />
  {:else if coverSet.photos.length}
    <div class="styles-set-grid">
      {#each coverSet.photos as photo (photo.path)}
        <button
          type="button"
          class="styles-set-tile"
          title={basename(photo.path)}
          disabled={coverSetBusy}
          onclick={() => chooseFromSet(photo)}
        >
          <ExportPhotoPreview {photo} label={basename(photo.path)} onmissing={() => dropFromSet(photo.path)} />
        </button>
      {/each}
    </div>
  {:else}
    <p class="styles-copy">{t('catalog.gridEmpty')}</p>
  {/if}
</EditDialog>

<EditDialog
  open={Boolean(deleteTarget)}
  compact
  title={deleteTarget?.is_imported ? deleteTarget.name : t('styles.deleteTitle', { name: deleteTarget?.name ?? '' })}
  onclose={() => (deleteTarget = null)}
>
  {#if !deleteTarget?.is_imported}<p class="styles-copy">{t('styles.deleteBody')}</p>{/if}
  {#snippet footer()}
    {#if deleteTarget?.is_imported}
      <Button variant="danger" size="sm" disabled={deleteBusy} onclick={confirmDelete}>{t('styles.deleteStyle')}</Button>
    {:else}
      <Button size="sm" disabled={exportBusy} onclick={() => exportStyle(deleteTarget)}>{t('styles.exportPackAction')}</Button>
      <HoldButton disabled={deleteBusy} onconfirm={confirmDelete}>{t('styles.deleteHold')}</HoldButton>
    {/if}
  {/snippet}
</EditDialog>

<BatchCompareModal
  open={Boolean(trial)}
  title={trial ? basename(trial.photos[trial.index]) : ''}
  src={trial?.before}
  afterSrc={trial?.after}
  pending={Boolean(trial?.pending)}
  error={trial?.error || ''}
  info={trial ? sampleInfo(trial.adjustments, applyUniform) : []}
  styleName={trial?.style?.name || ''}
  bars={trial ? computeToneBars(trial.style.adjustment_preview || {}) : []}
  index={trial?.index ?? 0}
  total={trial?.photos.length ?? 0}
  onprev={() => stepTrial(-1)}
  onnext={() => stepTrial(1)}
  onclose={() => (trial = null)}
/>

{#if open && mode === 'apply' && libraryDrag.kind}
  <div class="styles-drag-ghost" style:transform={`translate3d(${libraryDrag.x}px, ${libraryDrag.y}px, 0)`}>
    {libraryDrag.label}
  </div>
{/if}

<style>
  /* Collection's frame (lib-page, lib-page-row): the bar and the sidebar keep
     their places when switching between the two pages. */
  .styles-page {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    height: 100%;
    min-height: 0;
    overflow: hidden;
  }

  .styles-row {
    --resizable-pane-fallback-width: calc(var(--space-xl) * 9);
    display: flex;
    flex: 1;
    gap: var(--space-sm);
    align-items: stretch;
    min-height: 0;
    overflow: hidden;
  }

  .styles-views {
    display: flex;
    align-items: center;
    gap: var(--space-3xs);
  }

  .styles-main {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-md);
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
  }

  .personal-collage {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: minmax(0, 1fr);
    gap: var(--space-3xs);
    width: 100%;
    height: 100%;
    background: var(--bg);
  }

  .personal-collage img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .hero-nav-pill {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-sm);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-pill);
    background: var(--bg-input);
    color: var(--text-muted);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover),
      background var(--dur-base) var(--ease-out);
  }

  .hero-nav-pill:hover:not(:disabled) {
    border-color: var(--border-light);
    color: var(--text-bright);
  }

  .hero-nav-pill:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .hero-nav-pill.is-on {
    border-color: var(--primary-border);
    background: linear-gradient(110deg, var(--shadow-ink), var(--primary));
    box-shadow: 0 0 var(--space-xs) color-mix(in srgb, var(--primary) 35%, transparent);
    color: var(--text-bright);
  }

  .hero-nav-pill.is-learning {
    border-color: var(--border-light);
    background: linear-gradient(
      115deg,
      var(--bg-input) 45%,
      color-mix(in srgb, var(--success) 24%, var(--bg-input))
    );
    color: var(--text-bright);
  }

  .hero-nav-pill.is-locked {
    border-color: var(--warning-border);
    background: var(--bg-input);
    color: var(--warning);
  }

  .hero-pill-dot {
    width: var(--space-2xs);
    height: var(--space-2xs);
    border-radius: 50%;
    background: var(--border-light);
  }

  .hero-nav-pill.is-learning .hero-pill-dot {
    background: var(--success);
  }

  .hero-nav-pill.is-locked .hero-pill-dot {
    background: var(--warning);
  }

  .hero-pill-dial {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.45;
    stroke-linecap: round;
  }

  .styles-community {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 8), 1fr));
    gap: var(--space-md);
  }

  .styles-empty {
    display: grid;
    place-content: center;
    gap: var(--space-xs);
    min-height: 60%;
    color: var(--text-muted);
    text-align: center;
  }

  .styles-empty h3 {
    margin: 0;
    color: var(--text-bright);
    font: 700 var(--fs-lg) / 1.2 var(--mono);
  }

  .styles-empty p {
    margin: 0;
  }

  .styles-field {
    display: grid;
    gap: var(--space-2xs);
  }

  .styles-field span {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-transform: uppercase;
  }

  .styles-field input {
    padding: var(--space-2xs) var(--space-xs);
    border: 1px solid var(--border);
    background: var(--bg-input);
    color: var(--text-bright);
    font: var(--fs-xs) var(--mono);
  }

  .styles-copy {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .styles-set-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 4), 1fr));
    gap: var(--space-2xs);
  }

  .styles-set-tile {
    aspect-ratio: 3 / 2;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: none;
    cursor: pointer;
  }

  .styles-set-tile:hover,
  .styles-set-tile:focus-visible {
    border-color: var(--primary-border);
    outline: none;
  }

  .styles-error {
    margin: var(--space-xs) 0 0;
    color: var(--error);
    font-size: var(--fs-xs);
  }

  .styles-apply {
    display: flex;
    flex-direction: column;
    gap: var(--space-md);
    width: 100%;
    max-width: calc(var(--space-xl) * 52);
    min-width: 0;
  }

  .styles-apply-drop {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    padding: var(--space-sm) var(--space-md);
    border: 1px dashed var(--border-light);
    border-radius: var(--radius-lg);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .styles-apply-drop.armed {
    border-color: var(--text-muted);
  }

  .styles-apply-drop.armed.over {
    border-style: solid;
    border-color: var(--primary);
    background: var(--primary-bg);
    color: var(--primary);
  }

  .styles-drag-ghost {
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

  .styles-apply-card {
    display: grid;
    gap: var(--space-md);
    padding: var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
  }

  .styles-apply-loading {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .styles-apply-adjusted {
    margin-right: var(--space-sm);
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
</style>
