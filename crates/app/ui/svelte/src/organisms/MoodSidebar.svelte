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
  // Mood's column in Manual's panel: the photo, the strip and the viewer are
  // Manual's own; these controls write real levers on the open photo.
  import { onMount, untrack } from 'svelte';
  import { cubicOut } from 'svelte/easing';
  import { fly } from 'svelte/transition';
  import CameraProfileSelect from '../CameraProfileSelect.svelte';
  import ScopesPanel from '../ScopesPanel.svelte';
  import ScopeTabs from '../ScopeTabs.svelte';
  import Slider from '../Slider.svelte';
  import Button from '../atoms/Button.svelte';
  import RailModeIcon from '../atoms/RailModeIcon.svelte';
  import MoodColorPane from '../molecules/MoodColorPane.svelte';
  import AutoDevelopBar from '../molecules/AutoDevelopBar.svelte';
  import MoodDenoiseControl from '../molecules/MoodDenoiseControl.svelte';
  import MoodGallery from '../molecules/MoodGallery.svelte';
  import MoodSharpenControl from '../molecules/MoodSharpenControl.svelte';
  import MoodToneCurveBox from '../molecules/MoodToneCurveBox.svelte';
  import WbControls from '../molecules/WbControls.svelte';
  import MoodKnobs from '../motion/MoodKnobs.svelte';
  import MoodRose from '../motion/MoodRose.svelte';
  import MoodScope from '../motion/MoodScope.svelte';
  import { observeMotion } from '../motion/surface-kit.js';
  import { manualEdit, manualEditStore } from '../lib/store-bridge.js';
  import { librarySelectionStore } from '../lib/library-selection-bridge.js';
  import {
    invoke,
    libraryPreviewLargeUrl,
    libraryThumbnail,
    libraryThumbnailUrl,
    showToast,
  } from '../lib/library-bridge.js';
  import { resolveAssetIdByPath } from '../lib/asset-by-path.js';
  import { colourSetAtDefault } from '../lib/colorist-specs.js';
  import {
    clearHeight,
    clearSplit,
    dragHeight,
    dragSplit,
    loadHeight,
    loadSplit,
  } from '../lib/height-drag.js';
  import { ZERO_POSITIONS, createPreviewQueue, subtractPositions } from '../lib/mood-edit.js';
  import { HISTOGRAM_VIEWS } from '../lib/scopes-settings.js';
  import { t } from '../lib/i18n.js';
  import { switchColourMode } from '../../features/manual-edit/api.js';
  import { flushDevelopAutosave } from '../../features/manual-edit/autosave.js';
  import { cachedFrame } from '../../features/manual-edit/preview-frame-cache.js';
  import { onFrame } from '../../features/manual-edit/renderSession.js';

  // Scope settings and demand belong to the panel, which owns every scope. `mode` is its rail
  // mode, `onmode` sets it, and `tool` draws that mode's workspace, shown here under the scopes.
  // `marked` names the modes whose work is on the photo, as in Manual's mode menu.
  let { scopesSettings, onscopeschange, onscopes, mode = 'edit', marked = {}, onmode, tool } = $props();

  const SCOPE_VIEW_KEY = 'redlnx.mood.scopeView';
  const SCOPE_HEIGHT_KEY = 'redlnx.mood.scopeHeight';
  const SCOPE_HEIGHT = { initial: 104, min: 72, max: 360 };
  const SCOPE_SPLIT_KEY = 'redlnx.mood.scopeSplit';
  const SCOPE_SPLIT = { initial: 0.6, min: 0.3, max: 0.8 };
  const KNOBS_HEIGHT_KEY = 'redlnx.mood.knobsHeight';
  const KNOBS_HEIGHT = { min: 44, max: 150 };
  const LOOK_HEIGHT_KEY = 'redlnx.mood.lookHeight';
  const LOOK_HEIGHT = { initial: 224, min: 160, max: 440 };
  const LOOK_SPLIT_KEY = 'redlnx.mood.lookSplit';
  const LOOK_SPLIT = { initial: 0.48, min: 0.34, max: 0.66 };
  const VIDEO_SCOPES = ['waveform', 'parade', 'vectorscope'];
  const WORKSPACES = ['edit', 'color', 'styles', 'geometry', 'retouch', 'masks'];

  function stored(key) {
    try {
      return localStorage.getItem(key);
    } catch (_) {
      return null;
    }
  }

  function store(key, value) {
    try {
      localStorage.setItem(key, String(value));
    } catch (_) {}
  }

  const hasPhoto = $derived(Boolean($manualEditStore.adjustments));

  // ── Where the open photo's controls stand ───────────────────────────────
  let moodState = $state.raw(null);
  const openPath = $derived($manualEditStore.photoPath || null);
  const photoMood = $derived(moodState?.photos.find((photo) => photo.path === openPath) ?? null);
  // The controls a gesture moved, ahead of the write that settles them.
  let live = $state(null);
  let liveMono = $state(null);
  const shown = $derived({ ...(photoMood?.positions ?? ZERO_POSITIONS), ...live });
  const isMonochrome = $derived(
    liveMono !== null
      ? liveMono
      : Boolean(photoMood?.monochrome || shown.color <= -200 || $manualEditStore?.adjustments?.convert_to_grayscale),
  );

  // The positions are read on the develop the photo has now, unsaved edits
  // included: on entering, after each edit made outside the controls (a burst
  // of them once it rests), and before a gesture's first preview. `readOn` is
  // the develop they stand for.
  const READ_IDLE_MS = 150;
  const openDevelop = $derived($manualEditStore.adjustments ?? null);
  let readOn = null;
  let reading = Promise.resolve();
  let readAt = 0;
  let readTimer = null;

  function readPositions() {
    const { photoPath: path, adjustments } = manualEdit.getState();
    if (path && adjustments && adjustments !== readOn) {
      readOn = adjustments;
      readAt = Date.now();
      reading = invoke('mood_read', { paths: [path], open: adjustments })
        .then((state) => {
          if (readOn === adjustments) moodState = state;
        })
        .catch((error) => {
          if (readOn === adjustments) readOn = null;
          showToast(String(error), 'error');
        });
    }
    return reading;
  }

  $effect(() => {
    void openDevelop;
    clearTimeout(readTimer);
    if (!gesture) readTimer = setTimeout(readPositions, Date.now() - readAt < READ_IDLE_MS ? READ_IDLE_MS : 0);
  });

  const targets = () => (openPath ? [openPath] : []);

  // The photo's own white balance goes with its positions: a warmth or tint move on a photo
  // left As Shot starts from it.
  const editFor = (positions, extra = null) => {
    const { asShotTemperature, asShotTint } = manualEdit.getState();
    const kelvin = Number(asShotTemperature);
    return {
      photo: positions,
      ...(kelvin > 0 ? { as_shot: [kelvin, Number(asShotTint) || 0] } : {}),
      ...(extra ?? {}),
    };
  };

  // ── A gesture: the big photo previews, the release writes ───────────────
  // The preview is what the catalog holds after the write, so it owes no save;
  // an unsaved edit is saved first or the write (which reads the catalog)
  // drops it. A gesture moves the controls it names from where they were read
  // on its develop. Color and the grading wheels work in Colorist: a photo
  // outside it is carried there first (the HSL panel's switch), in the
  // gesture's history step, with the Mood its levers read as.
  const COLOUR_CONTROLS = ['color', 'shadows', 'midtones', 'highlights', 'global'];
  let gesture = null;

  async function prepare(owner, colour) {
    await readPositions();
    if (colour && (owner.base.colour_mode ?? 'Classic') !== 'Colorist') {
      const noted = owner.base.mood
        ? owner.base
        : await invoke('mood_preview', { path: owner.path, adjustments: owner.base, edit: {} });
      const develop = await switchColourMode('Colorist', { ...manualEdit.getState(), adjustments: noted });
      if (manualEdit.getState().photoPath !== owner.path) return;
      manualEdit.setAdjustments(develop, null, manualEdit.ADJUSTMENTS_FROM_USER, 'mood');
      owner.base = readOn = manualEdit.getState().adjustments;
    }
    if (manualEdit.getState().saveState !== 'saved') await flushDevelopAutosave().catch(() => {});
  }

  const gestureEdit = (owner, extra) => editFor({ ...(photoMood?.positions ?? ZERO_POSITIONS), ...owner?.change }, extra);

  const previews = createPreviewQueue(async ({ owner, extra }) => {
    try {
      await owner.ready;
      const edit = gestureEdit(owner, extra);
      const adjusted = await invoke('mood_preview', { path: owner.path, adjustments: owner.base, edit });
      if (manualEdit.getState().photoPath !== owner.path) return;
      manualEdit.setAdjustments(adjusted, null, manualEdit.ADJUSTMENTS_FROM_DISK, 'mood');
      readOn = manualEdit.getState().adjustments;
    } catch (error) {
      console.warn('[mood] preview failed', error);
    }
  });

  function move(change, extra = null) {
    const state = manualEdit.getState();
    if (!state.photoPath || !state.adjustments) return;
    if (!gesture || gesture.path !== state.photoPath) {
      gesture = { path: state.photoPath, base: state.adjustments, change: {} };
      gesture.ready = prepare(gesture, COLOUR_CONTROLS.some((key) => key in change));
      manualEdit.beginAdjustmentHistoryGesture('mood');
    }
    Object.assign(gesture.change, change);
    live = { ...gesture.change };
    if (extra && 'monochrome' in extra) liveMono = extra.monochrome;
    previews.push({ owner: gesture, extra });
  }

  async function commit(change, extra = null) {
    move(change, extra);
    const owner = gesture;
    gesture = null;
    await previews.settled();
    if (owner) manualEdit.endAdjustmentHistoryGesture('mood');
    const ready = await owner?.ready.then(
      () => true,
      (error) => showToast(String(error), 'error'),
    );
    const edit = gestureEdit(owner, extra);
    if (ready === true && (await write(edit))) settleLocal(edit);
    live = null;
    liveMono = null;
  }

  function knobMove(id, value) {
    const extra = id === 'color' ? { monochrome: value <= -200 } : null;
    move({ [id]: value }, extra);
  }

  function knobCommit(id, value) {
    const extra = id === 'color' ? { monochrome: value <= -200 } : null;
    void commit({ [id]: value }, extra);
  }

  async function write(edit) {
    try {
      const paths = targets();
      if (!paths.length) return true;
      const receipt = await invoke('mood_write', { paths, edit });
      if (receipt.skipped) showToast(t('mood.skipped', { count: receipt.skipped }), 'info');
      return true;
    } catch (error) {
      showToast(String(error), 'error');
      return false;
    }
  }

  // A switch or a film: one step, the big photo first, then the write.
  async function previewNow(edit) {
    const path = openPath;
    if (!path || !manualEdit.getState().adjustments) return;
    if (manualEdit.getState().saveState !== 'saved') await flushDevelopAutosave().catch(() => {});
    const adjusted = await invoke('mood_preview', { path, adjustments: manualEdit.getState().adjustments, edit });
    if (manualEdit.getState().photoPath === path) {
      manualEdit.setAdjustments(adjusted, null, manualEdit.ADJUSTMENTS_FROM_DISK, 'mood');
    }
  }

  async function setSwitch(field, on) {
    const edit = { [field === 'monochrome' ? 'monochrome' : 'smart_nr']: on };
    try {
      await previewNow(edit);
    } catch (error) {
      console.warn('[mood] preview failed', error);
    }
    if (!(await write(edit)) || !moodState) return;
    moodState = {
      ...moodState,
      photos: moodState.photos.map((photo) => (photo.path === openPath ? { ...photo, [field]: on } : photo)),
    };
  }

  // One film at a time, the last one asked: the amount can be asked again
  // before a write has landed.
  let filmAsked = null;
  let filmBusy = false;
  async function setFilm(key, amount) {
    filmAsked = { film: { key, amount } };
    if (filmBusy) return;
    filmBusy = true;
    try {
      while (filmAsked) {
        const edit = filmAsked;
        filmAsked = null;
        try {
          await previewNow(edit);
        } catch (error) {
          console.warn('[mood] preview failed', error);
        }
        await write(edit);
      }
    } finally {
      filmBusy = false;
    }
  }

  // A style is in the catalog when the command returns. `appliedStyle`: the
  // style applied since open and the develop under it (`base`, kept raw for
  // the store); `intensity` in percent. Clicking it again removes it.
  let styling = $state(false);
  let appliedStyle = $state.raw(null);
  async function applyStyle(style, intensity) {
    if (styling) return;
    if (appliedStyle?.id === style.id && appliedStyle.intensity === intensity) return void removeStyle();
    styling = true;
    try {
      const paths = targets();
      if (!paths.length) return;
      if (manualEdit.getState().saveState !== 'saved') await flushDevelopAutosave().catch(() => {});
      const path = openPath;
      const base = appliedStyle?.base ?? manualEdit.getState().adjustments;
      const adjusted = await invoke('mood_apply_style', { styleId: style.id, paths, strength: intensity, open: path });
      if (adjusted && manualEdit.getState().photoPath === path) {
        manualEdit.setAdjustments(adjusted, null, manualEdit.ADJUSTMENTS_FROM_DISK, 'mood');
      }
      if (openPath === path) {
        appliedStyle = { id: style.id, name: style.name, style, intensity, base };
      }
    } catch (error) {
      showToast(t('manualEdit.stylePacks.applyFailed', { message: String(error) }), 'error');
    } finally {
      styling = false;
    }
  }

  function restyle(intensity) {
    if (appliedStyle?.style && appliedStyle.intensity !== intensity) void applyStyle(appliedStyle.style, intensity);
  }

  function refreshMoodAfterAuto() {
    live = null;
    liveMono = null;
    return readPositions();
  }

  // Reset photo: the controls go back with the develop, read again on it.
  function photoReset() {
    live = null;
    liveMono = null;
    appliedStyle = null;
    filmAsked = null;
    return readPositions();
  }

  // Restore the develop under the style (one history step); the controls are
  // read again on it, since that develop carries its own Mood.
  async function removeStyle() {
    const { base } = appliedStyle;
    styling = true;
    try {
      manualEdit.setAdjustments(base, { glide: true }, manualEdit.ADJUSTMENTS_FROM_USER, 'mood');
      appliedStyle = null;
      await readPositions();
    } finally {
      styling = false;
    }
  }

  // The written positions without a second read: the photo moves its offset
  // from the set.
  function settleLocal(edit) {
    if (!moodState) return;
    moodState = {
      ...moodState,
      photos: moodState.photos.map((photo) =>
        photo.path === openPath
          ? {
              ...photo,
              positions: edit.photo,
              offset: subtractPositions(edit.photo, moodState.set),
              monochrome: edit.monochrome ?? photo.monochrome,
            }
          : photo,
      ),
    };
  }

  // Warmth and Tint are Manual's sliders on the Mood's positions: each step previews, and the
  // write follows once the slider rests, as with a knob turned by the wheel.
  const BALANCE_IDLE_MS = 350;
  let balanceTimer = null;
  function moveBalance(id, value) {
    move({ [id]: value });
    clearTimeout(balanceTimer);
    balanceTimer = setTimeout(() => void commit({}), BALANCE_IDLE_MS);
  }
  const balanceSpecs = $derived(
    [
      ['warmth', 'me-temperature-gradient'],
      ['tint', 'me-tint-gradient'],
    ].map(([id, trackClass]) => ({
      labelKey: `mood.knobs.${id}`,
      min: -100,
      max: 100,
      step: 1,
      defaultValue: 0,
      value: shown[id] ?? 0,
      trackClass,
      commit: (value) => moveBalance(id, value),
    })),
  );

  $effect(() => {
    void openPath;
    clearTimeout(balanceTimer);
    gesture = null;
    live = null;
    liveMono = null;
    appliedStyle = null;
  });

  // ── What the rose and the 3D scope look at ──────────────────────────────
  // The viewer's last frame; the native presenter has none, so the photo's
  // preview stands in.
  let frameUrl = $state(null);
  let thumbRevision = $state(0);
  // The open photo's catalog id, from the rows the strip was seeded with; a
  // photo opened from the console or dropped in has none, and is looked up.
  const seededAsset = $derived.by(() => {
    if (!openPath) return null;
    const selection = $librarySelectionStore;
    const rows = [
      ...Object.values(selection.assets),
      ...(selection.editContext?.seed || []),
      ...(selection.context || []),
    ];
    return rows.find((row) => row.path === openPath)?.asset_id ?? null;
  });
  let foundAsset = $state(null);
  $effect(() => {
    const path = openPath;
    if (!path || seededAsset || foundAsset?.path === path) return;
    untrack(() =>
      void resolveAssetIdByPath(path).then((id) => {
        if (openPath === path) foundAsset = { path, id };
      }),
    );
  });
  const openAsset = $derived(seededAsset ?? (foundAsset?.path === openPath ? foundAsset.id : null));
  const thumbUrl = $derived.by(() => {
    void thumbRevision;
    return openAsset ? libraryPreviewLargeUrl(openAsset) || libraryThumbnailUrl(openAsset) : null;
  });
  const surfaceImage = $derived(frameUrl ?? thumbUrl);

  $effect(() => {
    const asset = openAsset;
    frameUrl = null;
    if (asset && !libraryThumbnailUrl(asset)) {
      void libraryThumbnail(asset, 'visible').then(() => (thumbRevision += 1)).catch(() => {});
    }
  });

  // ── Workspaces under the scopes ─────────────────────────────────────────
  let colorOpen = $state(false);
  let galleryOpen = $state(false);
  let galleryCategory = $state(null);
  const activeWorkspace = $derived(
    mode !== 'edit' ? mode : colorOpen ? 'color' : galleryOpen ? 'styles' : 'edit',
  );
  const paneOpen = $derived(activeWorkspace !== 'edit');
  let motionAllowed = $state(true);
  const paneMs = $derived(motionAllowed ? 240 : 0);

  const colorMarked = $derived.by(() => {
    const adj = $manualEditStore?.adjustments;
    if (!adj) return false;
    if (!colourSetAtDefault(adj.colorist)) return true;
    return ['shadows', 'midtones', 'highlights', 'global'].some((zone) => {
      const point = shown[zone];
      return Array.isArray(point) && (point[0] !== 0 || point[1] !== 0);
    });
  });
  const stylesMarked = $derived(
    Boolean(appliedStyle || $manualEditStore?.adjustments?.look_pack),
  );
  const workspaceMarks = $derived({ ...marked, color: colorMarked, styles: stylesMarked });

  function workspaceLabel(key) {
    if (key === 'color') return t('mood.color');
    if (key === 'styles') return t('nav.styles');
    return t(`manualEdit.railMode.${key}`);
  }

  function workspaceTitle(key) {
    if (key === 'color') return t('mood.colorCorrection');
    if (key === 'styles') return t('mood.gallery');
    return t(`manualEdit.railMode.${key}`);
  }

  function selectWorkspace(next) {
    if (next === 'color') {
      colorOpen = true;
      galleryOpen = false;
      if (mode !== 'edit') onmode?.('edit');
      return;
    }
    if (next === 'styles') {
      galleryOpen = true;
      colorOpen = false;
      if (mode !== 'edit') onmode?.('edit');
      return;
    }
    colorOpen = false;
    galleryOpen = false;
    onmode?.(next);
  }

  onMount(() => {
    const offFrame = onFrame(() => {
      frameUrl = cachedFrame(manualEdit.getState().photoPath)?.url ?? frameUrl;
    });
    const refreshed = () => (thumbRevision += 1);
    window.addEventListener('redlnx:library-preview-updated', refreshed);
    window.addEventListener('redlnx:photo-reset', photoReset);
    const unmotion = observeMotion((allowed) => (motionAllowed = allowed));
    return () => {
      clearTimeout(readTimer);
      unmotion();
      offFrame();
      window.removeEventListener('redlnx:library-preview-updated', refreshed);
      window.removeEventListener('redlnx:photo-reset', photoReset);
      onscopes?.(false);
    };
  });

  // ── The scopes card: the histogram, and one scope picked beside it ──────
  // The picked one is a video scope (Manual's own setting, shared) or a 3D view.
  const histogramTabs = $derived(
    HISTOGRAM_VIEWS.map((key) => ({ key, label: t(`manualEdit.scopes.histogramViews.${key}`) })),
  );
  const viewLabel = (key) => t(VIDEO_SCOPES.includes(key) ? `manualEdit.scopes.${key}` : `mood.scopes.${key}`);
  const viewTabs = $derived([...VIDEO_SCOPES, 'cloud', 'relief'].map((key) => ({ key, label: viewLabel(key) })));
  const storedView = stored(SCOPE_VIEW_KEY);
  let scopeView = $state(['video', 'relief'].includes(storedView) ? storedView : 'cloud');
  const activeView = $derived(scopeView === 'video' ? scopesSettings.scopeType : scopeView);

  function setScopeView(key) {
    const video = VIDEO_SCOPES.includes(key);
    scopeView = video ? 'video' : key;
    store(SCOPE_VIEW_KEY, scopeView);
    if (video && scopesSettings.scopeType !== key) onscopeschange({ ...scopesSettings, scopeType: key });
  }

  // ── Resizable cards (persisted heights and splits, double-click resets) ─
  let scopesCard = null;
  const setScopeHeight = (height) => scopesCard?.style.setProperty('--mood-scope-height', `${height}px`);
  const setScopeSplit = (share) => scopesCard?.style.setProperty('--mood-scope-split', `${share * 100}%`);
  function applyScopeLayout(node) {
    scopesCard = node;
    setScopeHeight(loadHeight(SCOPE_HEIGHT_KEY, SCOPE_HEIGHT.min, SCOPE_HEIGHT.max) ?? SCOPE_HEIGHT.initial);
    setScopeSplit(loadSplit(SCOPE_SPLIT_KEY, SCOPE_SPLIT));
  }
  function startScopeSplit(event) {
    if (event.detail >= 2) {
      event.preventDefault();
      clearSplit(SCOPE_SPLIT_KEY);
      setScopeSplit(SCOPE_SPLIT.initial);
      return;
    }
    dragSplit(event, {
      container: scopesCard,
      key: SCOPE_SPLIT_KEY,
      cssVar: '--mood-scope-split',
      ...SCOPE_SPLIT,
      apply: setScopeSplit,
    });
  }
  function startScopeResize(event) {
    if (event.detail >= 2) {
      event.preventDefault();
      clearHeight(SCOPE_HEIGHT_KEY);
      setScopeHeight(SCOPE_HEIGHT.initial);
      return;
    }
    const stage = scopesCard?.querySelector('.mood-scope-stage');
    if (!stage) return;
    dragHeight(event, {
      key: SCOPE_HEIGHT_KEY,
      start: stage.getBoundingClientRect().height,
      min: SCOPE_HEIGHT.min,
      max: SCOPE_HEIGHT.max,
      apply: setScopeHeight,
    });
  }

  let knobsCard = null;
  let knobsCustomHeight = $state(false);
  const setKnobsHeight = (height) => {
    knobsCustomHeight = height != null;
    if (height == null) knobsCard?.style.removeProperty('--mood-knobs-height');
    else knobsCard?.style.setProperty('--mood-knobs-height', `${height}px`);
  };
  function applyKnobsLayout(node) {
    knobsCard = node;
    setKnobsHeight(loadHeight(KNOBS_HEIGHT_KEY, KNOBS_HEIGHT.min, KNOBS_HEIGHT.max));
  }
  function startKnobsResize(event) {
    if (event.detail >= 2) {
      event.preventDefault();
      clearHeight(KNOBS_HEIGHT_KEY);
      setKnobsHeight(null);
      return;
    }
    const dials = knobsCard?.querySelector('.mood-knobs-dials');
    if (!dials) return;
    dragHeight(event, {
      key: KNOBS_HEIGHT_KEY,
      start: dials.getBoundingClientRect().height,
      min: KNOBS_HEIGHT.min,
      max: KNOBS_HEIGHT.max,
      apply: setKnobsHeight,
    });
  }

  let lookCard = null;
  let lookStage = null;
  const setLookHeight = (height) => lookCard?.style.setProperty('--mood-look-height', `${height}px`);
  const setLookSplit = (share) => lookStage?.style.setProperty('--mood-look-split', `${share * 100}%`);
  function applyLookLayout(node) {
    lookCard = node;
    lookStage = node.querySelector('.mood-look-stage');
    setLookHeight(loadHeight(LOOK_HEIGHT_KEY, LOOK_HEIGHT.min, LOOK_HEIGHT.max) ?? LOOK_HEIGHT.initial);
    setLookSplit(loadSplit(LOOK_SPLIT_KEY, LOOK_SPLIT));
  }
  function startLookSplit(event) {
    if (event.detail >= 2) {
      event.preventDefault();
      clearSplit(LOOK_SPLIT_KEY);
      setLookSplit(LOOK_SPLIT.initial);
      return;
    }
    dragSplit(event, {
      container: lookStage,
      key: LOOK_SPLIT_KEY,
      cssVar: '--mood-look-split',
      ...LOOK_SPLIT,
      apply: setLookSplit,
    });
  }
  function startLookResize(event) {
    if (event.detail >= 2) {
      event.preventDefault();
      clearHeight(LOOK_HEIGHT_KEY);
      setLookHeight(LOOK_HEIGHT.initial);
      return;
    }
    if (!lookStage) return;
    dragHeight(event, {
      key: LOOK_HEIGHT_KEY,
      start: lookStage.getBoundingClientRect().height,
      min: LOOK_HEIGHT.min,
      max: LOOK_HEIGHT.max,
      apply: setLookHeight,
    });
  }

  // The panel pays for the scopes only while they are on screen.
  let scopesShown = $state(false);
  function watchScopes(node) {
    const observer = new IntersectionObserver(([entry]) => {
      scopesShown = entry.isIntersecting;
      onscopes?.(scopesShown);
    });
    observer.observe(node);
    return { destroy: () => observer.disconnect() };
  }
</script>

<div class="mood-sidebar" class:is-pane={paneOpen}>
  <div class="mood-scopes" use:watchScopes use:applyScopeLayout>
    <section class="mood-scope-cell">
      <header class="mood-scope-head">
        <span class="mood-scope-title">{t('manualEdit.sidebar.histogram')}</span>
        <ScopeTabs
          tabs={histogramTabs}
          active={scopesSettings.histogramView}
          onselect={(histogramView) => onscopeschange({ ...scopesSettings, histogramView })}
        />
      </header>
      <div class="mood-scope-stage">
        <ScopesPanel part="histogram" bare settings={scopesSettings} onchange={onscopeschange} open={scopesShown && hasPhoto} />
      </div>
    </section>
    <div
      class="mood-split"
      role="separator"
      aria-orientation="vertical"
      aria-label={t('mood.resize')}
      onpointerdown={startScopeSplit}
    ></div>
    <section class="mood-scope-cell">
      <header class="mood-scope-head is-corner">
        <ScopeTabs tabs={viewTabs} active={activeView} onselect={setScopeView} />
      </header>
      <div class="mood-scope-stage">
        {#if scopeView === 'video'}
          <ScopesPanel part="scopes" bare settings={scopesSettings} onchange={onscopeschange} open={scopesShown && hasPhoto} />
        {:else}
          <MoodScope image={surfaceImage} mode={scopeView} />
        {/if}
      </div>
    </section>
    <div
      class="mood-resize"
      role="separator"
      aria-orientation="horizontal"
      aria-label={t('mood.resize')}
      onpointerdown={startScopeResize}
    ></div>
  </div>

  <!-- Persistent workspace bar under the scopes: one click into any mode or back to Edit. -->
  <nav class="mood-mode-bar" aria-label={t('manualEdit.railMode.label')}>
    {#each WORKSPACES as key (key)}
      <Button
        block
        size="sm"
        variant={activeWorkspace === key ? 'primary' : 'ghost'}
        aria-pressed={activeWorkspace === key}
        title={workspaceTitle(key)}
        onclick={() => selectWorkspace(key)}
      >
        <span class="mood-mode-content">
          <span class="mood-mode-icon">
            <RailModeIcon mode={key} />
            {#if workspaceMarks[key]}<span class="mood-tool-mark" aria-hidden="true"></span>{/if}
          </span>
          <span class="mood-mode-label">{workspaceLabel(key)}</span>
        </span>
      </Button>
    {/each}
  </nav>

  <!-- Under the mode bar, the Smart controls or an opened workspace/gallery. -->
  <div class="mood-stage">
    {#if mode !== 'edit'}
      <div class="mood-pane is-tool" transition:fly={{ y: 36, duration: paneMs, easing: cubicOut }}>
        <div class="mood-tool">{@render tool?.()}</div>
      </div>
    {:else if colorOpen}
      <div class="mood-pane is-color" transition:fly={{ y: 36, duration: paneMs, easing: cubicOut }}>
        <MoodColorPane
          {shown}
          oninput={({ zone, point }) => move({ [zone]: point })}
          oncommit={({ zone, point }) => commit({ [zone]: point })}
        />
      </div>
    {:else if galleryOpen}
      <div class="mood-pane is-gallery" transition:fly={{ y: 36, duration: paneMs, easing: cubicOut }}>
        <MoodGallery
          monochrome={isMonochrome}
          activeStyle={appliedStyle}
          bind:category={galleryCategory}
          disabled={styling}
          onstyle={applyStyle}
          onfilm={setFilm}
          onintensity={restyle}
          onclear={removeStyle}
        />
      </div>
    {:else}
      <div class="mood-pane is-controls" transition:fly={{ y: 20, duration: paneMs, easing: cubicOut }}>
        <!-- Compact profile + WB top row, Warmth/Tint, and 2-column Sharpen / Denoise. -->
        <div class="mood-render">
          <div class="mood-render-top">
            <div class="mood-profile">
              {#if $manualEditStore.renderedSource}
                <span class="mood-raw-only">{t('manualEdit.rawOnly')}</span>
              {:else}
                <CameraProfileSelect compact />
              {/if}
            </div>
            <WbControls presets={false} />
          </div>
          {#if !$manualEditStore.renderedSource}
            <div class="mood-balance">
              {#each balanceSpecs as spec (spec.labelKey)}
                <Slider {spec} variant="develop" />
              {/each}
            </div>
          {/if}
          <div class="mood-detail-grid">
            <MoodSharpenControl />
            <MoodDenoiseControl
              smartNr={Boolean(photoMood?.smartNr)}
              onclearsmartnr={() => setSwitch('smartNr', false)}
            />
          </div>
        </div>

        <div class="mood-knobs" class:has-height={knobsCustomHeight} use:applyKnobsLayout>
          <AutoDevelopBar oncomplete={refreshMoodAfterAuto} />
          <MoodKnobs
            values={shown}
            monochrome={isMonochrome}
            oninput={({ id, value }) => knobMove(id, value)}
            oncommit={({ id, value }) => knobCommit(id, value)}
          />
          <div
            class="mood-resize"
            role="separator"
            aria-orientation="horizontal"
            aria-label={t('mood.resize')}
            onpointerdown={startKnobsResize}
          ></div>
        </div>

        <!-- Mood rose beside Tone / Parametric & Point curves, both resizable H+V. -->
        <div class="mood-look-card" use:applyLookLayout>
          <div class="mood-look-stage">
            <MoodRose
              x={shown.rose_x}
              y={shown.rose_y}
              image={surfaceImage}
              graded
              oninput={({ x, y }) => move({ rose_x: x, rose_y: y })}
              oncommit={({ x, y }) => commit({ rose_x: x, rose_y: y })}
            />
            <div
              class="mood-split"
              role="separator"
              aria-orientation="vertical"
              aria-label={t('mood.resize')}
              onpointerdown={startLookSplit}
            ></div>
            <MoodToneCurveBox />
          </div>
          <div
            class="mood-resize"
            role="separator"
            aria-orientation="horizontal"
            aria-label={t('mood.resize')}
            onpointerdown={startLookResize}
          ></div>
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  /* Exactly the rail's height: each card resizes independently and persists across sessions. */
  .mood-sidebar {
    container-type: inline-size;
    container-name: mood-rail;
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    box-sizing: border-box;
    min-width: 0;
    height: 100%;
    padding: var(--space-xs);
  }
  /* Persistent 6-mode strip under the scopes, styled in Classic's RailModeMenu idiom. */
  .mood-mode-bar {
    display: grid;
    flex: none;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-subtle);
    overflow: hidden;
  }
  /* Match `.kit-btn.sm` specificity so compact horizontal padding overrides Button's `0.85rem`. */
  .mood-mode-bar :global(.kit-btn.sm) {
    --kit-corners: none;
    position: relative;
    min-width: 0;
    padding: var(--space-2xs) var(--space-3xs);
    border: 0;
    border-radius: 0;
    background: transparent;
    color: var(--text-muted);
    font-size: var(--fs-3xs);
    letter-spacing: var(--track-tight);
  }
  .mood-mode-bar :global(.kit-btn.primary) {
    color: var(--primary);
  }
  .mood-mode-bar :global(.kit-btn.primary::before) {
    content: '';
    position: absolute;
    inset: 0 0 auto;
    height: 2px;
    background: linear-gradient(
      90deg,
      var(--primary) 0%,
      color-mix(in srgb, var(--primary) 30%, transparent) 55%,
      transparent 100%
    );
    pointer-events: none;
  }
  .mood-mode-bar :global(.kit-btn:not(:disabled):hover) {
    background: var(--surface-hover);
    color: var(--text-bright);
  }
  .mood-mode-bar :global(.kit-btn.primary:not(:disabled):hover) {
    color: var(--primary);
  }
  .mood-mode-content {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3xs);
    min-width: 0;
    max-width: 100%;
  }
  @container mood-rail (min-width: 560px) {
    .mood-mode-content {
      flex-direction: row;
      gap: var(--space-2xs);
    }
  }
  .mood-mode-icon {
    position: relative;
    display: grid;
    flex: none;
  }
  .mood-mode-icon :global(.rail-mode-icon),
  .mood-mode-icon :global(.mask-type-icon) {
    width: var(--space-sm);
    height: var(--space-sm);
  }
  .mood-mode-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mood-tool-mark {
    position: absolute;
    top: calc(-1 * var(--space-3xs));
    right: calc(-1 * var(--space-3xs));
    width: var(--space-3xs);
    height: var(--space-3xs);
    border-radius: 50%;
    background: var(--primary);
  }
  /* Both panes in one cell, so the leaving one and the coming one cross in place. */
  .mood-stage {
    display: grid;
    flex: 1 1 auto;
    min-height: 0;
    overflow: hidden;
  }
  .mood-pane {
    grid-area: 1 / 1;
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    min-width: 0;
    min-height: 0;
  }
  .mood-pane.is-gallery > :global(.mood-gallery) {
    flex: 1 1 0;
  }
  .mood-pane.is-controls {
    overflow-y: auto;
  }
  .mood-pane.is-controls > * {
    flex: none;
  }
  .mood-tool {
    flex: 1 1 0;
    min-height: 0;
    overflow-y: auto;
  }
  .mood-scopes,
  .mood-render,
  .mood-knobs,
  .mood-look-card {
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-subtle);
  }
  .mood-scopes {
    /* The rail's hide control floats over the card's top-right corner. */
    --mood-rail-clearance: calc(var(--rail-control-size) + var(--space-3xs));
    display: grid;
    flex: none;
    grid-template-columns: minmax(0, var(--mood-scope-split)) var(--space-xs) minmax(0, 1fr);
    row-gap: var(--space-2xs);
    padding: var(--space-xs) var(--space-xs) 0;
  }
  .mood-render {
    display: grid;
    gap: var(--space-2xs);
    padding: var(--space-xs);
  }
  .mood-render-top {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
  }
  .mood-render-top :global(.me-wb-row.no-presets) {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-3xs);
  }
  .mood-render-top :global(.me-wb-actions) {
    gap: var(--space-3xs);
  }
  .mood-render-top :global(.me-wb-actions .kit-btn),
  .mood-render-top :global(.me-wb-actions .me-tabstrip) {
    min-height: var(--space-lg);
  }
  .mood-render-top :global(.me-wb-actions .kit-btn) {
    min-width: var(--space-lg);
  }
  .mood-render-top :global(.me-wb-actions .me-tabstrip-tab) {
    padding: var(--space-3xs) var(--space-2xs);
    font-size: var(--fs-3xs);
  }
  .mood-balance {
    display: grid;
    gap: var(--space-3xs);
  }
  /* Warmth and Tint are short names: the track gets the room. */
  .mood-balance :global(.me-slider) {
    --me-label-w: 7ch;
  }
  .mood-detail-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2xs);
    min-width: 0;
  }
  .mood-profile {
    min-width: 0;
  }
  .mood-raw-only {
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.25 var(--mono);
  }
  .mood-knobs {
    display: flex;
    flex-direction: column;
    padding: var(--space-xs) var(--space-xs) 0;
  }
  .mood-knobs > :global(.auto-bar) {
    margin-top: var(--space-2xs);
    margin-bottom: var(--space-xs);
  }
  .mood-knobs.has-height :global(.mood-knobs-dials) {
    height: var(--mood-knobs-height);
    aspect-ratio: auto;
    max-height: none;
  }
  .mood-look-card {
    display: flex;
    flex-direction: column;
    padding: var(--space-xs) var(--space-xs) 0;
  }
  .mood-look-stage {
    display: grid;
    grid-template-columns: minmax(0, var(--mood-look-split, 48%)) var(--space-xs) minmax(0, 1fr);
    height: var(--mood-look-height, 224px);
    min-height: 0;
  }
  .mood-scope-cell {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .mood-scope-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
    min-width: 0;
  }
  .mood-scope-head.is-corner {
    margin-right: var(--mood-rail-clearance);
  }
  .mood-scope-title {
    overflow: hidden;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }
  /* Icons only, the name in the tooltip; the active one shows by its colour. */
  .mood-scope-head :global(.scope-tabs) {
    flex: none;
  }
  .mood-scope-head :global(.scope-tabs .kit-btn) {
    flex: none;
    padding: var(--space-3xs);
  }
  .mood-scope-head :global(.scope-tabs span),
  .mood-scope-head :global(.scope-tabs .kit-btn.primary::before) {
    display: none;
  }
  .mood-scopes .mood-scope-stage :global(.scope-canvas-wrap),
  .mood-scopes .mood-scope-stage :global(.mood-scope) {
    height: var(--mood-scope-height);
    aspect-ratio: auto;
  }
  .mood-scopes .mood-scope-stage :global(.scope-canvas-wrap.square) {
    width: auto;
    aspect-ratio: 1;
    margin-inline: auto;
  }
  .mood-split {
    position: relative;
    cursor: col-resize;
    touch-action: none;
  }
  .mood-split::after {
    content: '';
    position: absolute;
    top: 50%;
    left: 50%;
    width: 2px;
    height: var(--space-lg);
    border-radius: var(--radius-pill);
    background: var(--primary);
    opacity: 0;
    transform: translate(-50%, -50%);
    transition: opacity var(--dur-fast) var(--ease-hover);
  }
  .mood-split:hover {
    background: var(--primary-bg);
  }
  .mood-split:hover::after {
    opacity: 1;
  }
  .mood-resize {
    position: relative;
    grid-column: 1 / -1;
    height: var(--space-xs);
    cursor: row-resize;
    touch-action: none;
  }
  .mood-resize::after {
    content: '';
    position: absolute;
    top: 50%;
    left: 50%;
    width: var(--space-lg);
    height: 2px;
    border-radius: var(--radius-pill);
    background: var(--primary);
    opacity: 0;
    transform: translate(-50%, -50%);
    transition: opacity var(--dur-fast) var(--ease-hover);
  }
  .mood-resize:hover {
    background: var(--primary-bg);
  }
  .mood-resize:hover::after {
    opacity: 1;
  }
</style>
