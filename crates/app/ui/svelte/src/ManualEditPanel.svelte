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
  import { onMount, setContext, untrack } from 'svelte';
  import Button from './atoms/Button.svelte';
  import ClippingFilter from './atoms/ClippingFilter.svelte';
  import { photoEdit, manualEdit } from './lib/store-bridge.js';
  import { listen } from '../../core/tauri.js';
  import BasicPanel from './BasicPanel.svelte';
  import FilmNegativePanel from './FilmNegativePanel.svelte';
  import { film, filmShown } from './lib/film-negative.svelte.js';
  import HslPanel from './HslPanel.svelte';
  import CalibrationPanel from './CalibrationPanel.svelte';
  import DetailPanel from './DetailPanel.svelte';
  import AberrationPanel from './AberrationPanel.svelte';
  import EffectsPanel from './EffectsPanel.svelte';
  import LensBlurSection from './molecules/LensBlurSection.svelte';
  import GeometryPanel from './GeometryPanel.svelte';
  import CropOverlay from './CropOverlay.svelte';
  import ToneCurvePanel from './ToneCurvePanel.svelte';
  import ColorGradingPanel from './ColorGradingPanel.svelte';
  import ChromaticControls from './ChromaticControls.svelte';
  import NativePointColorControl from './NativePointColorControl.svelte';
  import CameraProfileSelect from './CameraProfileSelect.svelte';
  import ScopesPanel from './ScopesPanel.svelte';
  import NavigatorPanel from './NavigatorPanel.svelte';
  import SidebarRail from './SidebarRail.svelte';
  import SidebarSection from './SidebarSection.svelte';
  import EditHistoryControls from './EditHistoryControls.svelte';
  import MasksWorkspace from './MasksWorkspace.svelte';
  import MaskOverlay from './MaskOverlay.svelte';
  import MaskGeometryOverlay from './MaskGeometryOverlay.svelte';
  import BrushOverlay from './BrushOverlay.svelte';
  import ClickSelectOverlay from './ClickSelectOverlay.svelte';
  import MaskToolbar from './MaskToolbar.svelte';
  import MaskWorkingOverlay from './MaskWorkingOverlay.svelte';
  import RetouchOverlay from './RetouchOverlay.svelte';
  import CompareOverlay from './molecules/CompareOverlay.svelte';
  import ComparePane from './molecules/ComparePane.svelte';
  import RetouchPanel from './RetouchPanel.svelte';
  import PhotoChrome from './PhotoChrome.svelte';
  import SelectionFilmstrip from './SelectionFilmstrip.svelte';
  import TrayDropZones from './molecules/TrayDropZones.svelte';
  import RailModeMenu from './molecules/RailModeMenu.svelte';
  import GuidedUprightOverlay from './molecules/GuidedUprightOverlay.svelte';
  import DevelopStyleBrowser from './molecules/DevelopStyleBrowser.svelte';
  import SetMatchModal from './molecules/SetMatchModal.svelte';
  import { createSetMatch } from './lib/set-match.svelte.js';
  import { setMaskOverlay } from './lib/mask-ui-state.svelte.js';
  import { maskData } from './lib/masks.js';
  import { activeEffectCount } from './lib/effects-state.js';
  import { cropMode, toggleAspectLock, toggleCropTool } from './lib/crop-mode.svelte.js';
  import { autoStraighten } from './lib/geometry-ui-state.svelte.js';
  import { cycleCropGuide } from './lib/crop-guides.svelte.js';
  import { registerShortcutHandler } from './lib/shortcut-bridge.js';
  import { t } from './lib/i18n.js';
  import { openPhotoFromDialog } from '../../features/manual-edit/index.js';
  import { setPreviewZoom } from '../../features/manual-edit/preview-zoom.js';
  import {
    redrawNativeOverlay,
    setNativeOverlayAnimation,
    setScopeDemand,
  } from '../../features/manual-edit/renderSession.js';
  import { loadScopesSettings, saveScopesSettings, scopeDemand } from './lib/scopes-settings.js';
  import {
    SIDEBAR_SPECS,
    constrainSidebarWidth,
    loadHiddenSections,
    loadLastOpen,
    loadRailMode,
    loadSectionLayout,
    moveSection,
    saveHiddenSections,
    saveSectionLayout,
    loadSidebarSettings,
    saveLastOpen,
    saveRailMode,
    saveSidebarCollapsed,
    saveSidebarOpen,
    saveSidebarWidth,
    toggleSidebarSection,
  } from './lib/sidebar-settings.js';
  import { createSidebarLayout } from './lib/sidebar-layout.js';
  import { sectionDrag, startSectionDrag } from './lib/section-drag.svelte.js';
  import DevelopCloseGuard from './molecules/DevelopCloseGuard.svelte';
  import { contextTarget } from './lib/context-menu.svelte.js';
  import { viewerBackgroundMenu } from './lib/context-menu-rows.js';
  import { previewContentRect } from './lib/preview-geometry.js';
  import {
    VIEWER_BACKGROUNDS,
    getViewerBackground,
    loadViewerBackground,
    saveViewerBackground,
  } from './lib/viewer-background.js';
  import { trayDock } from './lib/tray-dock.svelte.js';
  import HoldEditHud from './molecules/HoldEditHud.svelte';
  import AdjustmentRadial from './molecules/AdjustmentRadial.svelte';
  import PhotoPicker from './molecules/PhotoPicker.svelte';
  import { radialTarget } from './lib/hold-edit.svelte.js';
  import MetadataPanel from './MetadataPanel.svelte';
  import PhotoArrivalOverlay from './atoms/PhotoArrivalOverlay.svelte';
  import MoodSidebar from './organisms/MoodSidebar.svelte';
  import { onSectionChanged } from './lib/shell-bridge.js';

  const FAMILIES = [
    { id: 'film-negative', labelKey: 'manualEdit.panels.filmNegative' },
    { id: 'basic', labelKey: 'manualEdit.panels.basic' },
    { id: 'tone-curve', labelKey: 'manualEdit.panels.toneCurve' },
    { id: 'hsl', labelKey: 'manualEdit.panels.hsl' },
    { id: 'color-grading', labelKey: 'manualEdit.panels.colorGrading' },
    { id: 'effects', labelKey: 'manualEdit.panels.effects' },
    { id: 'detail', labelKey: 'manualEdit.panels.detail' },
    { id: 'lens-blur', labelKey: 'manualEdit.lensBlur.section' },
    { id: 'point-color', labelKey: 'manualEdit.panels.pointColor' },
    { id: 'aberration', labelKey: 'manualEdit.panels.aberration' },
    { id: 'calibration', labelKey: 'manualEdit.panels.calibration' },
  ];

  const SCOPE_SECTIONS = [
    { id: 'histogram', titleKey: 'manualEdit.sidebar.histogram' },
    { id: 'video-scopes', titleKey: 'manualEdit.sidebar.scopes' },
  ];
  const DEFAULT_LAYOUT = Object.freeze({
    left: ['navigator', ...SCOPE_SECTIONS.map((scope) => scope.id), 'history'],
    right: ['profile', 'styles', ...FAMILIES.map((family) => family.id), 'metadata'],
  });
  const ALL_SECTIONS = [...DEFAULT_LAYOUT.left, ...DEFAULT_LAYOUT.right];
  // Tools serve every rail mode wherever they sit; edit panels exist only in Edit.
  const TOOL_SECTIONS = new Set(DEFAULT_LAYOUT.left);
  // Basic is the one panel every edit starts from, so it can never be hidden.
  const HIDEABLE_SECTIONS = ALL_SECTIONS.filter((id) => id !== 'basic');
  const SECTION_TITLES = {
    navigator: 'manualEdit.zoom.navigator',
    history: 'manualEdit.sidebar.history',
    profile: 'manualEdit.calibration.cameraProfile',
    styles: 'manualEdit.stylesDrawer.trigger',
    metadata: 'manualEdit.panels.metadata',
    ...Object.fromEntries(SCOPE_SECTIONS.map((scope) => [scope.id, scope.titleKey])),
    ...Object.fromEntries(FAMILIES.map((family) => [family.id, family.labelKey])),
  };
  const initialSidebar = loadSidebarSettings(ALL_SECTIONS, ALL_SECTIONS);

  // Mood adds a resizable right column (about a third of the width, with a readability floor);
  // viewer, strip and overlays stay Manual's.
  const MOOD_WIDTH_KEY = 'redlnx.mood.sidebarWidth';
  const MOOD_MIN_WIDTH = 460;
  const MOOD_SHARE = { initial: 0.35, max: 0.6 };
  function storedMood(key) {
    try {
      return localStorage.getItem(key);
    } catch (_) {
      return null;
    }
  }
  function storeMood(key, value) {
    try {
      localStorage.setItem(key, String(value));
    } catch (_) {}
  }
  let moodLayout = $state(false);
  let moodWidth = $state(Number(storedMood(MOOD_WIDTH_KEY)) || 0);
  let moodScopes = $state(false);
  $effect(() => onSectionChanged((section) => (moodLayout = section === 'mood')));
  const moodMin = () => {
    const max = Math.floor((layoutBody?.clientWidth || 0) * MOOD_SHARE.max);
    return max > 0 ? Math.min(MOOD_MIN_WIDTH, max) : MOOD_MIN_WIDTH;
  };
  const moodTrack = () => {
    const base =
      Math.round(moodWidth || (layoutBody?.clientWidth || 0) * MOOD_SHARE.initial) ||
      SIDEBAR_SPECS.right.defaultWidth;
    return Math.max(moodMin(), base);
  };

  let viewerBackground = $state(loadViewerBackground());
  const activeViewerBackground = $derived(getViewerBackground(viewerBackground));
  // The side-by-side and reference views give the viewer a second pane:
  // 'lr' beside the edit, 'tb' above it.
  const comparePanes = $derived.by(() => {
    const s = photoEdit;
    if (s.showReference && s.referencePhoto) return 'lr';
    if (!s.showBaseline) return null;
    return { side: 'lr', 'side-tb': 'tb' }[s.compareMode] ?? null;
  });
  const backgroundMenuRows = () =>
    viewerBackgroundMenu({
      backgrounds: VIEWER_BACKGROUNDS,
      current: viewerBackground,
      choose: (key) => {
        viewerBackground = key;
        saveViewerBackground(key);
      },
    });

  let layoutBody = $state(null);
  let leftWidth = $state(initialSidebar.leftWidth);
  let rightWidth = $state(initialSidebar.rightWidth);
  let leftCollapsed = $state(initialSidebar.leftCollapsed);
  let rightCollapsed = $state(initialSidebar.rightCollapsed);
  let leftOpen = $state(initialSidebar.leftOpen);
  let rightOpen = $state(initialSidebar.rightOpen);
  let railMode = $state(loadRailMode());
  let scopesSettings = $state(loadScopesSettings());
  let sectionLayout = $state(loadSectionLayout(DEFAULT_LAYOUT));
  let hiddenSections = $state(loadHiddenSections(HIDEABLE_SECTIONS));
  let customizing = $state(false);

  // The ends of the histogram whose clipped pixels the photo shows.
  let peek = $state(null);
  setContext('preview-clipping', (end) => (peek = end));
  const highlights = $derived(scopesSettings.clipHighlights || peek === 'highlights');
  const shadows = $derived(scopesSettings.clipShadows || peek === 'shadows');
  const clipping = $derived(
    [highlights && 'highlights', shadows && 'shadows'].filter(Boolean).join(' '),
  );
  const filterId = $derived(`me-clip-${clipping.replace(' ', '-')}`);

  const openFor = (side) => (side === 'left' ? leftOpen : rightOpen);
  const sideOf = (id) => (sectionLayout.left.includes(id) ? 'left' : 'right');
  const isOpen = (id) => openFor(sideOf(id)).includes(id);

  // While customizing every section stays listed (hidden ones dimmed); outside
  // it hidden ones are gone and edit panels follow the rail mode. Film negative
  // comes up on the photos that need it.
  function railSections(side) {
    return sectionLayout[side].filter(
      (id) =>
        (customizing || (!hiddenSections.includes(id) && (id !== 'film-negative' || filmShown(photoEdit)))) &&
        (railMode === 'edit' || TOOL_SECTIONS.has(id)),
    );
  }
  const leftSections = $derived(railSections('left'));
  const rightSections = $derived(railSections('right'));
  // The right rail always keeps its mode menu; only the left one can empty out.
  const leftHidden = $derived(leftCollapsed || moodLayout || (!customizing && leftSections.length === 0));
  let pageVisible = $state(false);
  let visibleSections = $state({});

  function watchSectionVisibility(node, id) {
    const observer = new IntersectionObserver(([entry]) => {
      visibleSections = { ...visibleSections, [id]: entry.isIntersecting };
    });
    observer.observe(node);
    return { destroy: () => {
      observer.disconnect();
      visibleSections = { ...visibleSections, [id]: false };
    } };
  }

  function sectionVisible(id) {
    const side = sideOf(id);
    return pageVisible && !!photoEdit.photoPath && !!visibleSections[id]
      && isOpen(id) && !hiddenSections.includes(id)
      && (side === 'left' ? !leftHidden : !rightCollapsed)
      && (railMode === 'edit' || TOOL_SECTIONS.has(id));
  }

  onMount(() => {
    const sync = () => { pageVisible = document.visibilityState === 'visible'; };
    sync();
    document.addEventListener('visibilitychange', sync);
    return () => {
      document.removeEventListener('visibilitychange', sync);
      void setScopeDemand({ histogram: false, waveform: false, vectorscope: false });
    };
  });

  function customizeFor(id) {
    if (!customizing) return null;
    const hidden = hiddenSections.includes(id);
    const tools = {
      moveLabel: t('manualEdit.sidebar.movePanel'),
      ondragstart: (event) => startSectionDrag(event, id, (target) => dropSection(id, target)),
    };
    if (!HIDEABLE_SECTIONS.includes(id)) return tools;
    return {
      ...tools,
      visibilityLabel: t(hidden ? 'manualEdit.sidebar.showPanel' : 'manualEdit.sidebar.hidePanel'),
      onvisibility: (nextHidden) => {
        hiddenSections = nextHidden
          ? [...hiddenSections, id]
          : hiddenSections.filter((key) => key !== id);
        saveHiddenSections(hiddenSections);
      },
    };
  }

  function dropSection(id, { side, overKey, edge }) {
    const from = sideOf(id);
    const rest = sectionLayout[side].filter((key) => key !== id);
    const beforeKey = !overKey ? null : edge === 'before' ? overKey : (rest[rest.indexOf(overKey) + 1] ?? null);
    sectionLayout = moveSection(sectionLayout, id, side, beforeKey);
    saveSectionLayout(sectionLayout);
    if (from === side || !openFor(from).includes(id)) return;
    setSectionsOpen(from, openFor(from).filter((key) => key !== id));
    setSectionsOpen(side, [...openFor(side), id]);
  }

  // Customizing needs every section on screen: Edit mode, both rails expanded
  // for the session (their stored collapse stays as the user left it).
  function toggleCustomize() {
    customizing = !customizing;
    if (!customizing) return;
    if (railMode !== 'edit') setRailMode('edit');
    leftCollapsed = false;
    rightCollapsed = false;
  }
  let lastPhotoPath = photoEdit.photoPath;
  // Mounted on first open and kept alive so the applied style and base develop
  // survive collapsing the section.
  let stylesMounted = $state(false);
  const stylesOpen = $derived(isOpen('styles') && railMode === 'edit' && !moodLayout && !customizing);
  $effect(() => {
    if (stylesOpen) stylesMounted = true;
  });
  const setMatch = createSetMatch();
  const canMatch = $derived(setMatch.targets(photoEdit.photoPath).length > 0);
  // The action lights once when a marked selection makes it available.
  let matchBlink = $state(false);
  let matchWasReady = false;
  $effect(() => {
    if (canMatch && !matchWasReady) matchBlink = true;
    matchWasReady = canMatch;
  });

  // Film negative left open on a scan does not count on a photo that hides it.
  const anyOpen = (side) => openFor(side).some((id) => id !== 'film-negative' || filmShown(photoEdit));
  const leftSectionsOpen = $derived(anyOpen('left'));
  const rightSectionsOpen = $derived(anyOpen('right'));

  const railModeLabels = $derived({
    menu: t('manualEdit.railMode.label'),
    edit: t('manualEdit.railMode.edit'),
    masks: t('manualEdit.railMode.masks'),
    retouch: t('manualEdit.railMode.retouch'),
    geometry: t('manualEdit.railMode.geometry'),
  });
  const effectsCount = $derived(activeEffectCount(photoEdit.adjustments));

  // A skin fix is a mask Retouch owns (`adjustments.retouch`), so it marks
  // Retouch and not Masks. In Smart mode Retouch also hosts Lens Blur.
  const railModeMarks = $derived.by(() => {
    const adjustments = photoEdit.adjustments;
    const masks = (adjustments?.masks ?? []).filter((mask) => maskData(mask).enabled !== false);
    const fixes = masks.filter((mask) => maskData(mask).adjustments?.retouch);
    return {
      masks: masks.length > fixes.length,
      retouch:
        fixes.length > 0 ||
        (adjustments?.spots ?? []).some((spot) => spot.enabled !== false) ||
        (moodLayout && Boolean(adjustments?.lens_blur?.enabled)),
    };
  });

  const sidebarLayout = createSidebarLayout({
    getLayout: () => layoutBody,
    getState: () => ({
      leftWidth,
      rightWidth: moodLayout ? moodTrack() : rightWidth,
      rightMinWidth: moodLayout ? moodMin() : SIDEBAR_SPECS.right.minWidth,
      maxBudget: moodLayout ? MOOD_SHARE.max : 0.5,
      leftCollapsed: leftHidden,
      rightCollapsed,
    }),
    specs: SIDEBAR_SPECS,
    onSettle: settleNativeOverlay,
  });

  // Show the open-a-RAW hint over the (empty) preview until anything is loading
  // or painted — the 3-zone skin stays visible the whole time for validation.
  const showHint = $derived(
    !photoEdit.adjustments &&
      !photoEdit.loading &&
      !photoEdit.openingPhotoPath,
  );

  // Bound ref to the hosted preview <img> (keeps its id for setupPreview); passed
  // to the CropOverlay so it can map screen geometry to image-fraction crop coords.
  let previewImg = $state(null);

  function watchPreviewSize(node) {
    return sidebarLayout.watch(node);
  }

  function settleNativeOverlay() {
    setPreviewZoom({});
    void redrawNativeOverlay();
  }

  let sidebarResizing = $state(false);

  function beginSidebarResize() {
    sidebarResizing = true;
    sidebarLayout.begin();
    void setNativeOverlayAnimation(true);
  }

  function endSidebarResize() {
    sidebarResizing = false;
    sidebarLayout.end();
    void setNativeOverlayAnimation(false);
  }

  function beginTrayResize() {
    void setNativeOverlayAnimation(true);
  }

  function endTrayResize() {
    void setNativeOverlayAnimation(false);
  }

  function commitWidth(side, width) {
    const next = constrainSidebarWidth(side, width);
    if (side === 'left') leftWidth = next;
    else rightWidth = next;
    saveSidebarWidth(side, next);
  }

  function toggleRail(side) {
    if (side === 'left') {
      leftCollapsed = !leftCollapsed;
      saveSidebarCollapsed(side, leftCollapsed);
    } else {
      rightCollapsed = !rightCollapsed;
      saveSidebarCollapsed(side, rightCollapsed);
    }
  }

  let lensBlurOpenToken = $state(0);

  function setSection(side, id, open) {
    const current = side === 'left' ? leftOpen : rightOpen;
    if (id === 'lens-blur' && open && !current.includes(id)) {
      lensBlurOpenToken += 1;
    }
    const next = toggleSidebarSection(current, id, open);
    setSectionsOpen(side, next);
  }

  // Called on a photo, Film negative comes up open.
  $effect(() => {
    if (!film.asked || film.asked !== photoEdit.photoPath) return;
    untrack(() => {
      if (!isOpen('film-negative')) setSection(sideOf('film-negative'), 'film-negative', true);
    });
  });

  function setSectionsOpen(side, next) {
    if (side === 'left') leftOpen = next;
    else rightOpen = next;
    saveSidebarOpen(side, next);
  }

  function toggleCollapseAll(side) {
    const open = openFor(side);
    const sections = sectionLayout[side];
    if (anyOpen(side)) {
      saveLastOpen(side, open);
      setSectionsOpen(side, []);
      return;
    }
    const fallback = sections.slice(0, 1);
    const restored = loadLastOpen(side, sections, fallback);
    setSectionsOpen(side, restored.length > 0 ? restored : fallback);
  }

  function setRailMode(mode) {
    if (railMode === 'masks' && mode !== 'masks') setMaskOverlay(false);
    if (mode !== 'edit') {
      customizing = false;
    }
    railMode = mode;
    saveRailMode(mode);
  }

  function selectRailMode(mode) {
    if (rightCollapsed) {
      rightCollapsed = false;
      saveSidebarCollapsed('right', false);
    }
    setRailMode(mode);
  }

  $effect(() => {
    if (!listen) return;
    let unlisten = null;
    let disposed = false;
    listen('depth-map-refreshed', ({ payload }) => {
      manualEdit.syncDerivedDepthRef(
        payload?.photoPath,
        payload?.lensCorrections,
        payload?.depthRef,
        payload?.maskOwner ?? null,
      );
    }).then((off) => {
      if (disposed) off();
      else unlisten = off;
    }).catch(() => {});
    return () => {
      disposed = true;
      if (unlisten) unlisten();
    };
  });

  $effect(() => {
    const mood = moodLayout && moodScopes && pageVisible && !!photoEdit.photoPath && !rightCollapsed;
    void setScopeDemand(
      scopeDemand(
        scopesSettings,
        sectionVisible('histogram') || sectionVisible('tone-curve') || mood,
        sectionVisible('video-scopes') || mood,
      ),
    );
  });

  $effect(() => {
    layoutBody;
    leftWidth;
    rightWidth;
    leftHidden;
    rightCollapsed;
    moodLayout;
    moodWidth;
    sidebarLayout.apply();
  });

  $effect(() => {
    const photoPath = photoEdit.photoPath;
    if (photoPath && photoPath !== lastPhotoPath) setRailMode('edit');
    lastPhotoPath = photoPath;
  });

  // R toggles the crop tool and, on close, returns to the panel it was
  // pressed from (from Geometry it only closes).
  let cropReturnMode = null;

  $effect(() => {
    const cropTool = registerShortcutHandler('develop.cropTool', {
      run: () => {
        if (cropMode.active && railMode === 'geometry') {
          toggleCropTool();
          if (cropReturnMode) selectRailMode(cropReturnMode);
          cropReturnMode = null;
          return;
        }
        cropReturnMode = railMode === 'geometry' ? null : railMode;
        selectRailMode('geometry');
        if (!cropMode.active) toggleCropTool();
      },
    });
    const lockRatio = registerShortcutHandler('develop.cropLockRatio', { run: toggleAspectLock });
    const guide = registerShortcutHandler('develop.cropGuide', { run: cycleCropGuide });
    const straighten = registerShortcutHandler('develop.autoStraighten', { run: () => void autoStraighten() });
    const clip = registerShortcutHandler('develop.clipping', {
      run: () => {
        peek = null;
        const on = !scopesSettings.clipHighlights && !scopesSettings.clipShadows;
        scopesSettings = saveScopesSettings({ ...scopesSettings, clipHighlights: on, clipShadows: on });
      },
    });
    return () => {
      clip();
      cropTool();
      lockRatio();
      guide();
      straighten();
    };
  });

  const onBackdrop = (node, event) =>
    event.target === node || event.target.classList?.contains('manual-edit-preview-pane');

  function openOnEmptyClick(node) {
    const onClick = (e) => {
      const current = manualEdit.getState();
      if (!onBackdrop(node, e)) return;
      if (
        current.loading ||
        current.photoPath ||
        current.adjustments ||
        current.openingPhotoPath
      ) {
        return;
      }
      openPhotoFromDialog();
    };
    node.addEventListener('click', onClick);
    return {
      destroy() {
        node.removeEventListener('click', onClick);
      },
    };
  }

  // Outside the displayed photo (zoom and pan included), tested by geometry:
  // image and overlays fill the pane, so the event target cannot tell.
  // Controls keep their click.
  function outsidePhoto(node, event) {
    if (event.target.closest?.('button, input, select, textarea, [role="toolbar"]')) return false;
    const photo = previewContentRect(previewImg, node);
    // No photo laid out (none open, or the image is between frames), or the
    // compare pane's own photo: the backdrop alone.
    if (!photo?.width || !photo?.height || event.target.closest?.('.manual-edit-preview-compare-pane')) {
      return onBackdrop(node, event);
    }
    const box = node.getBoundingClientRect();
    const x = event.clientX - box.left;
    const y = event.clientY - box.top;
    return x < photo.x || y < photo.y || x > photo.x + photo.width || y > photo.y + photo.height;
  }

  function backdropBackgroundMenu(node) {
    return contextTarget(node, (event) =>
      outsidePhoto(node, event) && !manualEdit.getState().loading ? backgroundMenuRows() : null,
    );
  }
</script>

<div class="me-svelte-panel">
  <!-- ── 3-ZONE BODY ────────────────────────────────────────────────────── -->
  <div
    bind:this={layoutBody}
    class="me-svelte-body"
    class:left-collapsed={leftHidden}
    class:right-collapsed={rightCollapsed}
    class:is-resizing={sidebarResizing}
  >
    {#snippet sectionContent(id)}
      {#if id === 'navigator'}
        <div class="manual-edit-panel-body is-flush">
          <NavigatorPanel image={previewImg} showLabel={false} />
        </div>
      {:else if id === 'histogram' || id === 'video-scopes'}
        <div class="manual-edit-panel-body is-flush" use:watchSectionVisibility={id}>
          <ScopesPanel
            part={id === 'histogram' ? 'histogram' : 'scopes'}
            settings={scopesSettings}
            onchange={(next) => (scopesSettings = saveScopesSettings(next))}
            open={sectionVisible(id)}
          />
        </div>
      {:else if id === 'history'}
        <div class="manual-edit-panel-body"><EditHistoryControls /></div>
      {:else if id === 'profile'}
        <div class="manual-edit-profile-bar">
          {#if photoEdit.renderedSource}
            <span class="manual-edit-field-label">{t('manualEdit.rawOnly')}</span>
          {:else}
            <CameraProfileSelect />
          {/if}
        </div>
      {:else if id === 'styles'}
        <div class="manual-edit-panel-body is-flush">
          {#if stylesMounted}
            <DevelopStyleBrowser active={stylesOpen} />
          {/if}
        </div>
      {:else if id === 'metadata'}
        <div class="manual-edit-panel-body"><MetadataPanel /></div>
      {:else if id === 'film-negative'}
        <div class="manual-edit-panel-body"><FilmNegativePanel /></div>
      {:else if id === 'basic'}
        <div class="manual-edit-panel-body"><BasicPanel /></div>
      {:else if id === 'tone-curve'}
        <div class="manual-edit-panel-body" use:watchSectionVisibility={id}><ToneCurvePanel /></div>
      {:else if id === 'color-grading'}
        <div class="manual-edit-panel-body"><ColorGradingPanel /></div>
      {:else if id === 'point-color'}
        <div class="manual-edit-panel-body">
          <ChromaticControls><NativePointColorControl /></ChromaticControls>
        </div>
      {:else if id === 'hsl'}
        <div class="manual-edit-panel-body"><HslPanel /></div>
      {:else if id === 'detail'}
        <div class="manual-edit-panel-body"><DetailPanel /></div>
      {:else if id === 'aberration'}
        <div class="manual-edit-panel-body"><AberrationPanel /></div>
      {:else if id === 'calibration'}
        <div class="manual-edit-panel-body"><CalibrationPanel /></div>
      {:else if id === 'lens-blur'}
        <div class="manual-edit-panel-body"><LensBlurSection autoEnableToken={lensBlurOpenToken} /></div>
      {:else if id === 'effects'}
        <div class="manual-edit-panel-body" use:watchSectionVisibility={id}><EffectsPanel visible={sectionVisible(id)} /></div>
      {/if}
    {/snippet}

    {#snippet section(id, side)}
      <SidebarSection
        id={`me-section-${id}`}
        key={id}
        {side}
        title={t(SECTION_TITLES[id])}
        subtitle={id === 'styles' ? `${t('mood.galleryOpen.alterEgo')} / ${t('mood.galleryOpen.films')} / ${t('mood.galleryOpen.essentials')}` : null}
        badge={id === 'effects' && effectsCount > 0 ? effectsCount : null}
        open={openFor(side).includes(id)}
        hidden={hiddenSections.includes(id)}
        customize={customizeFor(id)}
        dragging={sectionDrag.key === id}
        dropEdge={sectionDrag.overKey === id ? sectionDrag.edge : null}
        ontoggle={(open) => setSection(side, id, open)}
        onsettle={settleNativeOverlay}
      >
        {@render sectionContent(id)}
      </SidebarSection>
    {/snippet}

    {#snippet railModeHeader()}
      <RailModeMenu active={railMode} labels={railModeLabels} marked={railModeMarks} onselect={selectRailMode} />
    {/snippet}

    {#snippet actions()}
      {#if canMatch}
        <div class="me-actions">
          <div class="me-match me-auto-action is-ready" class:is-blinking={matchBlink} onanimationend={() => (matchBlink = false)}>
            <Button block size="sm" disabled={setMatch.match.busy} onclick={setMatch.start}>
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <rect x="2" y="3.5" width="5.5" height="9" rx="1" />
                <rect x="8.5" y="3.5" width="5.5" height="9" rx="1" />
              </svg>
              {t('manualEdit.setMatch.action')}
            </Button>
          </div>
        </div>
      {/if}
    {/snippet}

    <!-- The rail mode's workspace: under Manual's sections, or in Mood's column under its scopes. -->
    {#snippet railTool()}
      {#if railMode === 'masks'}
        <MasksWorkspace />
      {:else if railMode === 'retouch'}
        <RetouchPanel showLensBlur={moodLayout} />
      {:else if railMode === 'geometry'}
        <div class="manual-edit-panel-body"><GeometryPanel /></div>
      {/if}
    {/snippet}

    <SidebarRail
      side="left"
      layout={layoutBody}
      collapsed={leftHidden}
      empty={moodLayout || (!customizing && leftSections.length === 0)}
      width={leftWidth}
      minWidth={SIDEBAR_SPECS.left.minWidth}
      defaultWidth={SIDEBAR_SPECS.left.defaultWidth}
      sectionsOpen={leftSectionsOpen}
      collapseLabel={t(leftCollapsed ? 'manualEdit.sidebar.expandLeft' : 'manualEdit.sidebar.collapseLeft')}
      resizeLabel={t('manualEdit.sidebar.resizeLeft')}
      collapseAllLabel={t(leftSectionsOpen ? 'manualEdit.sidebar.collapseAll' : 'manualEdit.sidebar.expandAll')}
      getmax={() => sidebarLayout.max('left')}
      ontogglecollapse={() => toggleRail('left')}
      oncollapseall={() => toggleCollapseAll('left')}
      onresizestart={beginSidebarResize}
      oncommit={(width) => commitWidth('left', width)}
      onsettle={endSidebarResize}
    >
      {#each leftSections as id (id)}
        {#if id === 'basic'}{@render actions()}{/if}
        {@render section(id, 'left')}
      {/each}
    </SidebarRail>

    <!-- Center: hosted setupPreview + zoom/pan/fit/1:1 -->
    <div class="me-svelte-center dock-{trayDock.position}" use:watchPreviewSize>
      <div
        id="me-svelte-preview-area"
        class="manual-edit-preview-area"
        class:native-preview-scopes-open={sectionVisible('histogram') || sectionVisible('video-scopes')}
        class:is-cropping={photoEdit.cropTool}
        class:is-side={!!comparePanes}
        class:is-side-tb={comparePanes === 'tb'}
        data-viewer-background={activeViewerBackground.key}
        style:--me-viewer-bg={activeViewerBackground.token}
        data-clipping={clipping || undefined}
        style:--me-clipping={clipping ? `url(#${filterId})` : null}
        use:openOnEmptyClick
        use:backdropBackgroundMenu
        use:radialTarget
      >
        {#if comparePanes}
          <ComparePane image={previewImg} />
        {/if}
        <div class="manual-edit-preview-pane">
          {#if clipping}
            {#key filterId}
              <ClippingFilter id={filterId} {highlights} {shadows} />
            {/key}
          {/if}
          <img
            bind:this={previewImg}
            id="me-svelte-preview-image"
            class="manual-edit-preview-image hidden"
            alt="Preview"
          />
          <img
            id="me-svelte-preview-ghost"
            class="manual-edit-preview-image manual-edit-preview-ghost hidden"
            alt=""
            aria-hidden="true"
          />
          <MaskOverlay image={previewImg} />
          <MaskGeometryOverlay image={previewImg} modeActive={railMode === 'masks'} />
          <!-- Interactive crop rectangle (S6) — shows when the Geometry "Crop"
               section is open; writes transform.crop.* on the one store. -->
          <CropOverlay image={previewImg} modeActive={railMode === 'geometry'} />
          <GuidedUprightOverlay image={previewImg} modeActive={railMode === 'geometry'} />
          <BrushOverlay image={previewImg} modeActive={railMode === 'masks'} />
          <ClickSelectOverlay image={previewImg} modeActive={railMode === 'masks'} />
          <MaskWorkingOverlay modeActive={railMode === 'masks'} />
          <MaskToolbar modeActive={railMode === 'masks'} />
          <RetouchOverlay image={previewImg} modeActive={railMode === 'retouch'} />
          <CompareOverlay image={previewImg} />
          <PhotoArrivalOverlay
            photo={photoEdit}
            tone={activeViewerBackground.tone}
          />
          {#if showHint}
            <button
              class="me-svelte-empty-hint"
              type="button"
              onclick={() => openPhotoFromDialog()}
            >
              <span>{t('manualEdit.empty.title')}</span>
              <span class="me-svelte-empty-sub">{t('manualEdit.empty.hint')}</span>
            </button>
          {/if}
        </div>
      </div>
      <PhotoChrome
        {customizing}
        hasHidden={hiddenSections.length > 0}
        mood={moodLayout}
        oncustomize={moodLayout ? null : toggleCustomize}
      />
      <SelectionFilmstrip
        onresizestart={beginTrayResize}
        onresizeend={endTrayResize}
        onsettle={settleNativeOverlay}
        mood={moodLayout}
      />
      <TrayDropZones />
    </div>

    <SetMatchModal
      open={setMatch.match.open}
      photos={setMatch.match.proposal?.photos ?? []}
      guidePath={setMatch.match.guidePath}
      heteroWarning={setMatch.match.proposal?.heteroWarning ?? false}
      onconfirm={setMatch.apply}
      oncancel={setMatch.close}
    />

    <SidebarRail
      side="right"
      layout={layoutBody}
      collapsed={rightCollapsed}
      width={moodLayout ? moodTrack() : rightWidth}
      minWidth={moodLayout ? moodMin() : SIDEBAR_SPECS.right.minWidth}
      defaultWidth={moodLayout ? Math.max(moodMin(), Math.round((layoutBody?.clientWidth || 0) * MOOD_SHARE.initial)) : SIDEBAR_SPECS.right.defaultWidth}
      sectionsOpen={moodLayout || rightSectionsOpen}
      collapseLabel={t(rightCollapsed ? 'manualEdit.sidebar.expandRight' : 'manualEdit.sidebar.collapseRight')}
      resizeLabel={t('manualEdit.sidebar.resizeRight')}
      collapseAllLabel={t(rightSectionsOpen ? 'manualEdit.sidebar.collapseAll' : 'manualEdit.sidebar.expandAll')}
      getmax={() => (moodLayout ? Math.floor((layoutBody?.clientWidth || 0) * MOOD_SHARE.max) : sidebarLayout.max('right'))}
      ontogglecollapse={() => toggleRail('right')}
      oncollapseall={moodLayout ? null : () => toggleCollapseAll('right')}
      onresizestart={beginSidebarResize}
      oncommit={(width) => {
        if (!moodLayout) return commitWidth('right', width);
        moodWidth = width;
        storeMood(MOOD_WIDTH_KEY, width);
      }}
      onsettle={endSidebarResize}
      header={moodLayout ? null : railModeHeader}
    >
      {#if moodLayout}
        <MoodSidebar
          {scopesSettings}
          onscopeschange={(next) => (scopesSettings = saveScopesSettings(next))}
          onscopes={(visible) => (moodScopes = visible)}
          mode={railMode}
          marked={railModeMarks}
          onmode={selectRailMode}
          tool={railTool}
        />
      {:else}
        {#each rightSections as id (id)}
          {#if id === 'basic'}{@render actions()}{/if}
          {@render section(id, 'right')}
        {/each}
        {@render railTool()}
      {/if}
    </SidebarRail>
  </div>
</div>

<HoldEditHud />
<AdjustmentRadial />
<PhotoPicker />

<DevelopCloseGuard />

<style>
  /* The section + mount root sizing must escape Svelte scoping (they wrap this
     component). #section-manual-edit-svelte uses the base .content-section toggle
     (its id ≠ the vanilla panel's), so we make it a full-bleed, full-height flex
     column here, not in the global stylesheet. */
  /* Full bleed: cancel the global .main-content 2rem padding so the
     editing workspace runs edge-to-edge (unlike the other, padded sections). The
     negative margin + height calc reclaim the padded box; width:auto then fills. */
  :global(#section-manual-edit-svelte.content-section.active) {
    --me-bleed: -2rem;
    display: flex;
    flex-direction: column;
    max-width: none;
    margin: var(--me-bleed);
    height: calc(100% + 4rem);
    min-height: 0;
    background: var(--bg);
  }
  :global(#manual-edit-svelte-root) {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }

  .me-svelte-panel {
    display: grid;
    grid-template-rows: 1fr;
    flex: 1;
    min-height: 0;
  }

  .me-svelte-body {
    position: relative;
    display: grid;
    --me-left-width: calc(var(--space-xl) * 8.5);
    --me-right-width: calc(var(--space-xl) * 11);
    --me-left-track: var(--me-left-width);
    --me-right-track: var(--me-right-width);
    grid-template-columns: var(--me-left-track) minmax(0, 1fr) var(--me-right-track);
    min-height: 0;
    overflow: hidden;
    transition: grid-template-columns var(--dur-drawer) var(--ease-drawer);
  }
  /* The drag sets the width: the column follows the pointer, never eases. */
  .me-svelte-body.is-resizing {
    transition: none;
  }

  .me-actions {
    display: flex;
    flex: none;
    flex-direction: column;
    gap: var(--space-2xs);
    padding: var(--space-xs) var(--space-sm);
  }
  .me-auto-action.is-ready :global(.kit-btn) {
    color: var(--text-bright);
    background: linear-gradient(
      115deg,
      var(--bg-input) 35%,
      color-mix(in srgb, var(--primary) 24%, var(--bg-input))
    );
  }
  @media (prefers-reduced-motion: no-preference) {
    .me-match.is-blinking {
      animation: me-match-blink 0.7s ease-in-out 1;
    }
  }
  @keyframes me-match-blink {
    50% {
      opacity: 0.35;
    }
  }
  .me-actions :global(.kit-btn[aria-disabled='true']) {
    color: var(--text-muted);
    cursor: not-allowed;
  }
  .me-actions svg {
    width: var(--space-md);
    height: var(--space-md);
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .me-svelte-body.left-collapsed {
    --me-left-track: 0;
  }
  .me-svelte-body.right-collapsed {
    --me-right-track: 0;
  }

  /* The section header's own bottom padding is the only space under its title
     (it mirrors the space above), so neither this body nor the panel it hosts
     adds a top inset of its own. */
  .manual-edit-panel-body {
    padding-block: 0 var(--space-3xs);
    padding-inline: var(--space-2xs);
  }
  .manual-edit-panel-body > :global(:first-child) {
    padding-top: 0;
  }
  .manual-edit-panel-body.is-flush {
    padding-block: 0;
    padding-inline: 0;
  }

  .me-svelte-center {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    overflow: hidden;
  }
  /* The photo tray docks bottom (default), left or right. On a side dock the
     centre becomes a row and the tray, still the last child, takes the edge the
     dock names - `row-reverse` puts it on the left without moving the markup. */
  /* Side docks: the tray sits BESIDE the preview, but the photo chrome stays a
     single full-width row pinned under both. A flex row would have laid all
     three siblings side by side and squeezed the chrome into a column. */
  .me-svelte-center.dock-left,
  .me-svelte-center.dock-right {
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
  }
  .me-svelte-center.dock-right {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  .me-svelte-center.dock-left {
    grid-template-columns: auto minmax(0, 1fr);
  }
  .me-svelte-center.dock-right > :global(.manual-edit-preview-area),
  .me-svelte-center.dock-left > :global(.selection-tray) {
    grid-area: 1 / 1;
    min-width: 0;
  }
  .me-svelte-center.dock-right > :global(.selection-tray),
  .me-svelte-center.dock-left > :global(.manual-edit-preview-area) {
    grid-area: 1 / 2;
    min-width: 0;
  }
  .me-svelte-center.dock-left > :global(.photo-chrome),
  .me-svelte-center.dock-right > :global(.photo-chrome) {
    grid-area: 2 / 1 / 3 / -1;
  }
  /* The hosted preview area (global .manual-edit-preview-area) fills the cell. */
  .me-svelte-center :global(.manual-edit-preview-area) {
    position: relative;
    flex: 1;
    min-height: 0;
  }

  :global(body:not(.native-preview-presented)) .manual-edit-preview-area[data-clipping]
    :global(:is(.manual-edit-preview-image, img.me-compare-fallback, .me-compare-fallback img, .me-reference-still)) {
    filter: var(--me-clipping);
  }

  .me-svelte-empty-hint {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-xs);
    padding: var(--space-lg);
    text-align: center;
    color: var(--text-muted);
    background: transparent;
    border: 0;
    font: inherit;
    cursor: pointer;
  }
  .me-svelte-empty-sub {
    font-size: var(--fs-xs);
    opacity: 0.8;
  }

</style>
