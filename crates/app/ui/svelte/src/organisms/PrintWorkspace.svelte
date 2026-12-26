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
  import { tick, untrack } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { basename } from '../../shared/path.js';
  import { formatMinutesSeconds } from '../../shared/utils.js';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import PillSwitch from '../molecules/PillSwitch.svelte';
  import PrintControlsPanel from '../molecules/PrintControlsPanel.svelte';
  import PrintLayoutsRail from '../molecules/PrintLayoutsRail.svelte';
  import PrintPhotoTray from '../molecules/PrintPhotoTray.svelte';
  import PrintTablePage from '../molecules/PrintTablePage.svelte';
  import RangeSlider from '../molecules/RangeSlider.svelte';
  import { openContextMenu } from '../lib/context-menu.svelte.js';
  import { cancelExport, pickExportDir, warnDeviceNotices } from '../lib/export-bridge.js';
  import { stemOf } from '../lib/export-filename.js';
  import {
    invoke,
    lastDir,
    pickSaveFile,
    rememberDir,
    showToast,
    t,
  } from '../lib/library-bridge.js';
  import { librarySelectionStore } from '../lib/library-selection-bridge.js';
  import {
    listPrintJobs,
    listPrintLayouts,
    loadPlateAsset,
    loadPrintSoftProofLut,
    openPrintSheet,
    printProofKey,
    proofImageUrl,
  } from '../lib/print-sheet.svelte.js';
  import { overlap } from '../lib/print/arrange.js';
  import {
    addPhotos,
    changeCrop,
    changePlaces,
    closePrint,
    desk,
    endGesture,
    movePhoto,
    photoName,
    redo,
    rememberSettings,
    set,
    setPrinted,
    undo,
  } from '../lib/print/desk.svelte.js';
  import { runPrintJob } from '../lib/print/export.js';
  import { carried } from '../lib/print/handling.svelte.js';
  import { aspectOf, captionOf, photoUrl, pixelsOf } from '../lib/print/photos.svelte.js';
  import {
    contentArea,
    normalizeCrop,
    packCells,
    pageSize,
    placePhoto,
  } from '../lib/print/sheet.js';
  import { fitText, printFontReady, textWidth } from '../lib/print/text.js';
  import { PRINT_SIZES, UNITS, formatSize, pixelsToDpi } from '../lib/print/units.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { PROOF_SPACES, softProof } from '../lib/soft-proof.svelte.js';
  import { EDIT_SECTIONS } from '../lib/shell-bridge.js';
  import { wheelZoom } from '../lib/wheel-zoom.js';
  import { core } from '../lib/store-bridge.js';

  const LOW_DPI = 200;
  const WINDOW_RADIUS = 2;

  let modalEl = $state(null);
  let deskEl = $state(null);
  // The sheets in the desk's window or just outside it: the overview draws
  // these alone.
  const nearSheets = new SvelteSet();
  let nearObserver = null;
  function watchNear(node, number) {
    nearObserver ??= new IntersectionObserver(
      (entries) => {
        for (const { target, isIntersecting } of entries) {
          const at = Number(target.dataset.sheetPage);
          if (isIntersecting) nearSheets.add(at);
          else nearSheets.delete(at);
        }
      },
      { root: node.closest('.desk'), rootMargin: '50%' },
    );
    nearObserver.observe(node);
    return {
      destroy() {
        nearObserver?.unobserve(node);
        nearSheets.delete(number);
      },
    };
  }
  let viewport = $state({ width: 720, height: 540 });
  let zoomMode = $state('fit');
  let customZoom = $state(1);
  let overview = $state(false);
  let currentPage = $state(0);
  let fontReadyTick = $state(0);

  let savedLayouts = $state([]);
  let savedJobs = $state([]);
  let plateAssets = $state({});

  // The colours of the profile in use, `{ key, lut }`: the ones of another choice
  // are never shown for it.
  let proof = $state.raw(null);
  const proofKey = $derived.by(() => {
    const output = desk.settings?.output;
    return desk.open && output?.profile ? printProofKey({ ...output, paperWhite: desk.paperWhite }) : '';
  });
  const provable = $derived(Boolean(proofKey) && proof?.key === proofKey && proof.lut.length > 0);
  const proofLut = $derived(desk.softProof && provable ? proof.lut : null);
  let proofedUrls = $state({});

  const counted = (noun, count) => t(`print.${noun}${count === 1 ? 'One' : 'Many'}`, { count });

  let choosing = $state(false);
  let progress = $state(null);
  let cancelling = $state(false);
  let failures = $state([]);

  // Ctrl/Cmd+P on the library's selection or the export's; in the editor the
  // filmstrip answers it.
  $effect(() => {
    return registerShortcutHandler('global.print', {
      when: () => !desk.open && !Object.values(EDIT_SECTIONS).includes(core.getState().currentSection),
      run: () => {
        const section = core.getState().currentSection;
        if (section === 'post') {
          window.dispatchEvent(new CustomEvent('redlnx:print-from-export'));
          return;
        }
        let selState = null;
        librarySelectionStore.subscribe((val) => (selState = val))();
        const selected = Object.values(selState?.assets || {});
        const viewSeed = selState?.editContext?.seed || selState?.context || [];
        if (selected.length) {
          openPrintSheet(selected, viewSeed.length ? async () => viewSeed : null);
          return;
        }
        showToast(t('print.noPhotosSelected'), 'info');
      },
    });
  });

  // Escape closes workspace unless rendering/picking.
  $effect(() => {
    if (!desk.open) return;
    return registerShortcutHandler('global.dismiss', {
      when: () => desk.open,
      enabled: () => !progress && !choosing,
      run: () => closePrint(),
    });
  });

  // Load saved layouts & jobs each time the workspace opens; wait for print font.
  $effect(() => {
    if (!desk.open) return;
    currentPage = 0;
    overview = false;
    zoomMode = 'fit';
    failures = [];
    void printFontReady.then(() => (fontReadyTick += 1));
    void listPrintLayouts()
      .then((list) => (savedLayouts = list ?? []))
      .catch(() => {});
    void listPrintJobs()
      .then((list) => (savedJobs = list ?? []))
      .catch(() => {});
  });

  // Persist settings changes softly while open.
  $effect(() => {
    if (desk.open && desk.settings) rememberSettings(desk.settings);
  });

  // Measure the center desk viewport so Fit zoom always shows a generous sheet.
  $effect(() => {
    const node = deskEl;
    if (!desk.open || !node) return;
    const measure = () => {
      viewport = { width: node.clientWidth || 720, height: node.clientHeight || 540 };
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => {
      observer.disconnect();
      nearObserver?.disconnect();
      nearObserver = null;
      nearSheets.clear();
    };
  });

  // The keys of the workspace answer from the moment it opens.
  $effect(() => {
    if (!desk.open || !modalEl) return;
    const previous = document.activeElement;
    modalEl.focus({ preventScroll: true });
    return () => {
      if (previous?.isConnected) previous.focus({ preventScroll: true });
    };
  });

  // Load identity plate logo asset whenever chosen.
  async function ensurePlateAsset(reference) {
    if (!reference || plateAssets[reference]) return;
    const loaded = await loadPlateAsset(reference);
    if (loaded) plateAssets = { ...plateAssets, [reference]: loaded };
  }

  $effect(() => {
    const ref = desk.settings?.plate?.on && desk.settings.plate.kind === 'image' ? desk.settings.plate.image : '';
    if (ref) void ensurePlateAsset(ref);
  });

  // Every profile a sheet is set in is read, wherever it came from (the list, an
  // imported file, a saved job): one it cannot be written in is given up, said why.
  $effect(() => {
    const key = proofKey;
    if (!key) return;
    const { profile, intent, blackPoint } = untrack(() => desk.settings.output);
    const paperWhite = untrack(() => desk.paperWhite);
    let live = true;
    void loadPrintSoftProofLut({ profile, intent, blackPoint, paperWhite }).then(
      (lut) => {
        if (live) proof = { key, lut };
      },
      (error) => {
        if (!live) return;
        set({ output: { profile: '' } });
        desk.softProof = false;
        showToast(String(error), 'error');
      },
    );
    return () => (live = false);
  });

  // A photo that fills the sheet is proofed at the size it shows, a contact
  // sheet's many small ones at theirs.
  function getProofedUrl(rawUrl, shownPx) {
    if (!proofLut || !rawUrl) return rawUrl;
    const maxDim = shownPx > 640 ? 1600 : 640;
    const key = `${proofKey}|${maxDim}|${rawUrl}`;
    if (proofedUrls[key]) return proofedUrls[key];
    void proofImageUrl(rawUrl, proofLut, proofKey, maxDim).then(
      (nextUrl) => {
        if (nextUrl && nextUrl !== rawUrl && proofedUrls[key] !== nextUrl) {
          proofedUrls = { ...proofedUrls, [key]: nextUrl };
        }
      },
      (error) => {
        if (!desk.softProof) return;
        desk.softProof = false;
        showToast(String(error), 'error');
      },
    );
    return rawUrl;
  }

  const settings = $derived(desk.settings);
  const page = $derived(settings ? pageSize(settings) : { width: 210, height: 297 });
  const pageCount = $derived(Math.max(1, desk.plan.count));
  const safePage = $derived(Math.min(currentPage, pageCount - 1));

  // Scale in CSS px per mm: Fit frames the active sheet cleanly in the desk.
  const fitScale = $derived.by(() => {
    const padX = settings?.guides.rulers ? 80 : 52;
    const padY = settings?.guides.rulers ? 92 : 60;
    const availW = Math.max(240, viewport.width - padX);
    const availH = Math.max(240, viewport.height - padY);
    return Math.min(availW / page.width, availH / page.height);
  });
  // Physical 100% scale: 96 CSS px / 25.4 mm ≈ 3.7795 px/mm.
  const actualScale = 96 / 25.4;
  const overviewScale = $derived.by(() => {
    const targetW = Math.max(140, Math.min(220, (viewport.width - 96) / 3));
    return targetW / page.width;
  });
  const sheetScale = $derived(
    overview
      ? overviewScale
      : zoomMode === 'fit'
        ? fitScale
        : zoomMode === '100'
          ? actualScale
          : fitScale * customZoom,
  );
  const zoomPercent = $derived(Math.round((sheetScale / actualScale) * 100));

  // Paper brightness & contrast compensation preview filter (matches backend curve).
  const toneFilter = $derived.by(() => {
    if (!settings) return '';
    const { brightness, contrast } = settings.output;
    if (brightness === 0 && contrast === 0) return '';
    const b = 1 + (brightness / 100) * 0.45;
    const c = 1 + (contrast / 100) * 0.7;
    return `brightness(${b.toFixed(3)}) contrast(${c.toFixed(3)})`;
  });

  // Job info footer line rendered on sheet when page.info is toggled.
  const jobInfoLine = $derived.by(() => {
    if (!settings) return '';
    const parts = [];
    parts.push(settings.output.dpi === 'native' ? t('print.dpiNative') : `${settings.output.dpi} dpi`);
    if (settings.output.profile) {
      const id = settings.output.profile;
      const found =
        softProof.profiles.find((profile) => profile.id === id)?.name ||
        PROOF_SPACES.find((space) => space.id === id)?.name ||
        id;
      parts.push(found);
    } else {
      parts.push(t('print.colorPrinter'));
    }
    if (settings.output.sharpen !== 'off') {
      parts.push(`${settings.output.sharpen} (${settings.output.media})`);
    }
    return parts.join(', ');
  });

  // Shared `about` callbacks passed to both screen (`PrintTablePage`) and export (`runPrintJob`).
  const about = $derived.by(() => {
    void fontReadyTick;
    const current = settings;
    const assets = plateAssets;
    const info = jobInfoLine;
    return {
      aspect: (item) => aspectOf(item),
      caption: (item, index) => (current ? captionOf(item, index, current) : []),
      fit: (line, width, size) => fitText(line, width, size),
      plate: (widthMm) => {
        if (!current?.plate.on) return null;
        if (current.plate.kind === 'image') {
          const meta = assets[current.plate.image];
          if (!meta) return null;
          return { width: widthMm, height: widthMm * (meta.height / meta.width) };
        }
        const words = current.plate.text.trim();
        if (!words) return null;
        const unitWidth = Math.max(0.5, textWidth(words, 1));
        const size = Math.min(28, Math.max(2.5, widthMm / unitWidth));
        return { width: textWidth(words, size), height: size * 1.25, size };
      },
      info,
    };
  });

  const plateUrl = (reference) => plateAssets[reference]?.url ?? null;

  // Detect overlapping cells on package / free pages.
  const overlapping = $derived.by(() => {
    const ids = new Set();
    if (!settings || settings.kind === 'grid') return ids;
    const byPage = new Map();
    for (const cell of settings.cells) {
      const list = byPage.get(cell.page) ?? [];
      list.push(cell);
      byPage.set(cell.page, list);
    }
    for (const list of byPage.values()) {
      for (let i = 0; i < list.length; i += 1) {
        for (let j = i + 1; j < list.length; j += 1) {
          if (overlap(list[i], list[j])) {
            ids.add(list[i].id);
            ids.add(list[j].id);
          }
        }
      }
    }
    return ids;
  });

  // Count how many placed photos on current page fall below 200 dpi (real effective DPI).
  const lowDpiCount = $derived.by(() => {
    if (!settings) return 0;
    let count = 0;
    const samplePages = Math.min(pageCount, 12);
    for (let p = 0; p < samplePages; p += 1) {
      for (const cell of desk.plan.cellsOf(p)) {
        if (!cell.item) continue;
        const px = pixelsOf(cell.item);
        if (!px) continue;
        const placed = placePhoto(settings, cell, px.width / px.height);
        const dpi = Math.round(pixelsToDpi(Math.max(px.width, px.height), Math.max(placed.image.width, placed.image.height)));
        if (dpi < LOW_DPI) count += 1;
      }
    }
    return count;
  });

  // Currently selected cell object from the plan.
  const selectedCell = $derived.by(() => {
    if (!desk.cell || !settings) return null;
    for (let p = 0; p < pageCount; p += 1) {
      for (const cell of desk.plan.cellsOf(p)) {
        if (cell.id === desk.cell) {
          const placed = placePhoto(
            settings,
            cell,
            cell.item ? aspectOf(cell.item) : cell.box.width / cell.box.height,
          );
          return { ...cell, pageIndex: p, placed };
        }
      }
    }
    return null;
  });

  const selectedPlace = $derived.by(() => {
    if (!settings || settings.kind === 'grid' || !desk.cell) return null;
    const placeId = desk.cell.split('/')[0];
    return settings.cells.find((place) => place.id === placeId) ?? null;
  });

  const paperLabel = $derived(
    settings
      ? settings.paper.id === 'custom'
        ? formatSize(page.width, page.height, settings.unit)
        : t(`print.papers.${settings.paper.id}`)
      : '',
  );

  // Page scrolling and navigation.
  async function jumpToPage(index) {
    const next = Math.max(0, Math.min(pageCount - 1, index));
    currentPage = next;
    await tick();
    const el = deskEl?.querySelector(`[data-sheet-page="${next}"]`);
    el?.scrollIntoView({ behavior: 'smooth', block: 'center' });
  }

  function handleDeskScroll() {
    if (overview || !deskEl) return;
    const box = deskEl.getBoundingClientRect();
    const midY = box.top + box.height / 2;
    let bestPage = currentPage;
    let bestDist = Infinity;
    for (const number of nearSheets) {
      const node = deskEl.querySelector(`[data-sheet-page="${number}"]`);
      if (!node) continue;
      const rect = node.getBoundingClientRect();
      const dist = Math.abs(rect.top + rect.height / 2 - midY);
      if (dist < bestDist) {
        bestDist = dist;
        bestPage = number;
      }
    }
    if (bestPage !== currentPage) currentPage = bestPage;
  }

  function focusPhoto(key) {
    if (!settings) return;
    for (let p = 0; p < pageCount; p += 1) {
      const hit = desk.plan.cellsOf(p).find((cell) => cell.item?.key === key);
      if (hit) {
        desk.cell = hit.id;
        overview = false;
        void jumpToPage(p);
        return;
      }
    }
  }

  function dropPhotoFromTray(photoKey, cellId) {
    if (!settings) return;
    const item = desk.doc.items.find((entry) => entry.key === photoKey);
    if (item && !item.on) setPrinted([photoKey], true);
    if (settings.kind === 'free') {
      changePlaces((places) =>
        places.map((place) => (place.id === cellId ? { ...place, photo: photoKey } : place)),
      );
      desk.cell = cellId;
      return;
    }
    const targetKey = document.querySelector(`[data-print-cell="${CSS.escape(cellId)}"]`)?.dataset.printPhoto;
    if (targetKey && targetKey !== photoKey) movePhoto(photoKey, targetKey);
  }

  // Package & Free page actions.
  function addPackagePrint(width, height) {
    if (!settings) return;
    const id = `cell-${Date.now()}-${Math.floor(Math.random() * 1000)}`;
    const prints = [...settings.cells.map((c) => ({ id: c.id, width: c.width, height: c.height })), { id, width, height }];
    const packed = packCells(settings, prints);
    changePlaces(() => packed);
    desk.cell = `${id}/${safePage}`;
  }

  function autoArrangePackage() {
    if (!settings || !settings.cells.length) return;
    const prints = settings.cells.map((c) => ({ id: c.id, width: c.width, height: c.height }));
    changePlaces(() => packCells(settings, prints));
  }

  function addFreeCell() {
    if (!settings) return;
    const area = contentArea(settings);
    const id = `cell-${Date.now()}-${Math.floor(Math.random() * 1000)}`;
    const width = Math.min(area.width * 0.48, 90);
    const height = Math.min(area.height * 0.42, 120);
    const offset = (settings.cells.filter((c) => c.page === safePage).length % 5) * 8;
    changePlaces((places) => [
      ...places,
      {
        id,
        page: safePage,
        x: area.x + offset,
        y: area.y + offset,
        width,
        height,
        turn: 0,
        locked: false,
        photo: null,
        crop: normalizeCrop(),
        fill: null,
      },
    ]);
    desk.cell = id;
  }

  function addExtraPage() {
    if (!settings) return;
    const nextPage = settings.cells.reduce((last, c) => Math.max(last, c.page + 1), 1);
    const area = contentArea(settings);
    const id = `cell-${Date.now()}`;
    changePlaces((places) => [
      ...places,
      {
        id,
        page: nextPage,
        x: area.x,
        y: area.y,
        width: Math.min(area.width * 0.6, 120),
        height: Math.min(area.height * 0.5, 160),
        turn: 0,
        locked: false,
        photo: null,
        crop: normalizeCrop(),
        fill: null,
      },
    ]);
    void jumpToPage(nextPage);
  }

  function duplicateSelectedPlace() {
    if (!selectedPlace) return;
    const id = `cell-${Date.now()}`;
    changePlaces((places) => [
      ...places,
      { ...selectedPlace, id, x: selectedPlace.x + 10, y: selectedPlace.y + 10 },
    ]);
    desk.cell = settings.kind === 'free' ? id : `${id}/${safePage}`;
  }

  function rotateSelectedPlace() {
    if (!selectedPlace) return;
    changePlaces((places) =>
      places.map((p) =>
        p.id === selectedPlace.id ? { ...p, turn: (p.turn + 1) % 4 } : p,
      ),
    );
  }

  function toggleLockSelectedPlace() {
    if (!selectedPlace) return;
    changePlaces((places) =>
      places.map((p) => (p.id === selectedPlace.id ? { ...p, locked: !p.locked } : p)),
    );
  }

  function shiftLayer(delta) {
    if (!selectedPlace || !settings) return;
    changePlaces((places) => {
      const idx = places.findIndex((p) => p.id === selectedPlace.id);
      const next = Math.max(0, Math.min(places.length - 1, idx + delta));
      if (idx < 0 || idx === next) return places;
      return places.toSpliced(idx, 1).toSpliced(next, 0, places[idx]);
    });
  }

  function removeSelectedPlace() {
    if (!selectedPlace) return;
    changePlaces((places) => places.filter((p) => p.id !== selectedPlace.id));
    desk.cell = null;
  }

  // Right-click context menu on a sheet cell.
  function openCellMenu(event, cell) {
    const groups = [
      cell.item && [
        {
          id: 'toggle-fill',
          icon: 'cover',
          label: cell.placed.filled ? t('print.fit') : t('print.fill'),
          onselect: () => changeCrop(cell, () => ({ fill: !cell.placed.filled })),
        },
        cell.placed.filled && {
          id: 'reset-crop',
          icon: 'undo',
          label: t('print.resetCrop'),
          onselect: () => changeCrop(cell, () => ({ crop: normalizeCrop() })),
        },
      ],
      settings.kind !== 'grid' && [
        {
          id: 'rotate-cell',
          icon: 'turn',
          label: t('print.rotate90'),
          onselect: rotateSelectedPlace,
        },
        {
          id: 'dup-cell',
          icon: 'copy',
          label: t('print.duplicateCell'),
          onselect: duplicateSelectedPlace,
        },
        {
          id: 'del-cell',
          icon: 'remove',
          label: t('print.removeCell'),
          danger: true,
          onselect: removeSelectedPlace,
        },
      ],
      cell.item && [
        {
          id: 'remove-photo',
          icon: 'reject',
          label: t('print.remove'),
          danger: true,
          onselect: () => setPrinted([cell.item.key], false),
        },
      ],
    ];
    openContextMenu(event, groups);
  }

  // Keyboard navigation, reorder, delete, undo/redo inside Print Workspace.
  function handleKeyDown(event) {
    if (!desk.open) return;
    const tag = event.target?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || event.target?.isContentEditable) {
      return;
    }
    const mod = event.ctrlKey || event.metaKey;
    if (mod && event.key.toLowerCase() === 'z') {
      event.preventDefault();
      if (event.shiftKey) redo();
      else undo();
      return;
    }
    if (mod && event.key.toLowerCase() === 'y') {
      event.preventDefault();
      redo();
      return;
    }
    if (event.key === 'Delete' || event.key === 'Backspace') {
      if (settings.kind !== 'grid' && selectedPlace) {
        event.preventDefault();
        removeSelectedPlace();
      } else if (selectedCell?.item) {
        event.preventDefault();
        setPrinted([selectedCell.item.key], false);
        desk.cell = null;
      }
      return;
    }
    const arrows = ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'];
    if (!arrows.includes(event.key) || !settings) return;
    const pageCells = desk.plan.cellsOf(safePage);
    if (!pageCells.length) return;
    event.preventDefault();
    const curIdx = Math.max(0, pageCells.findIndex((c) => c.id === desk.cell));
    const cols = settings.kind === 'grid' ? settings.grid.columns : 1;
    const delta =
      event.key === 'ArrowLeft'
        ? -1
        : event.key === 'ArrowRight'
          ? 1
          : event.key === 'ArrowUp'
            ? -cols
            : cols;
    const nextIdx = Math.max(0, Math.min(pageCells.length - 1, curIdx + delta));
    if (event.shiftKey || event.altKey) {
      const fromKey = pageCells[curIdx]?.item?.key;
      const toKey = pageCells[nextIdx]?.item?.key;
      if (fromKey && toKey && fromKey !== toKey) {
        movePhoto(fromKey, toKey);
      }
    }
    desk.cell = pageCells[nextIdx].id;
  }

  // Output execution (PDF, JPEG per page, Native OS Print).
  async function executeOutput(mode) {
    if (!desk.printed.length || !settings) return;
    let output = null;
    let fileStem = '';

    const defaultStem =
      desk.printed.length === 1
        ? stemOf(desk.printed[0].asset.path)
        : settings.page.title.trim() || t('print.fileName');

    if (mode === 'pdf') {
      choosing = true;
      try {
        const picked = await pickSaveFile(lastDir('print'), `${defaultStem}.pdf`, 'pdf');
        if (!picked?.path) return;
        rememberDir('print', picked.dir);
        output = picked.path;
      } catch (error) {
        showToast(String(error), 'error');
        return;
      } finally {
        choosing = false;
      }
    } else if (mode === 'jpeg') {
      choosing = true;
      try {
        if (pageCount === 1) {
          const picked = await pickSaveFile(lastDir('print'), `${defaultStem}.jpg`, 'jpg');
          if (!picked?.path) return;
          rememberDir('print', picked.dir);
          output = picked.path;
        } else {
          const dir = await pickExportDir(lastDir('print'));
          if (!dir) return;
          rememberDir('print', dir);
          output = dir;
          fileStem = defaultStem;
        }
      } catch (error) {
        showToast(String(error), 'error');
        return;
      } finally {
        choosing = false;
      }
    }

    failures = [];
    cancelling = false;
    progress = { stage: 'photos', total: desk.printed.length, completed: 0, currentFile: '', secondsLeft: 0 };
    try {
      const report = await runPrintJob({
        doc: $state.snapshot(desk.doc),
        mode,
        output,
        fileStem,
        about,
        onprogress: (update) => (progress = update),
      });
      await warnDeviceNotices();
      failures = report?.failures ?? [];
      if (mode === 'pdf') {
        showToast(t('print.saved', { path: report.path }), 'success');
      } else if (mode === 'jpeg') {
        showToast(t('print.savedJpeg', { count: report.pages, path: report.path }), 'success');
      }
    } catch (error) {
      if (String(error).includes('export cancelled')) showToast(t('common.cancelled'), 'info');
      else showToast(String(error), 'error');
    } finally {
      progress = null;
    }
  }

  async function stopOutput() {
    cancelling = true;
    await cancelExport().catch((error) => showToast(String(error), 'error'));
  }

  const MIN_SCALE = 0.4;
  const MAX_SCALE = 16;

  /// Brings the sheets closer by `factor`, the point under `pointer` staying
  /// where it is; without one, the middle of the desk.
  async function zoomBy(factor, pointer = null) {
    if (!deskEl) return;
    const box = deskEl.getBoundingClientRect();
    const x = pointer?.clientX ?? box.left + box.width / 2;
    const y = pointer?.clientY ?? box.top + box.height / 2;
    const sheets = [...deskEl.querySelectorAll('[data-sheet-page] > :first-child')];
    const away = ({ top, bottom }) => Math.max(top - y, y - bottom, 0);
    const sheet = sheets
      .map((node) => ({ node, rect: node.getBoundingClientRect() }))
      .sort((one, other) => away(one.rect) - away(other.rect))[0];
    const next = Math.min(MAX_SCALE, Math.max(MIN_SCALE, sheetScale * factor));
    overview = false;
    customZoom = next / fitScale;
    zoomMode = 'custom';
    if (!sheet) return;
    const { rect, node } = sheet;
    await tick();
    const now = node.getBoundingClientRect();
    deskEl.scrollLeft += now.left + ((x - rect.left) / rect.width) * now.width - x;
    deskEl.scrollTop += now.top + ((y - rect.top) / rect.height) * now.height - y;
  }

  // What the desk shows over the sheets and in which unit: none of it prints.
  const GUIDES = { rulers: 'guideRulers', margins: 'guideMargins', cells: 'guideCells', sizes: 'guideSizes' };
  function openViewMenu(event) {
    openContextMenu(event, [
      Object.entries(GUIDES).map(([id, label]) => ({
        id,
        label: t(`print.${label}`),
        selected: settings.guides[id],
        onselect: () => set({ guides: { [id]: !settings.guides[id] } }),
      })),
      Object.keys(UNITS).map((id) => ({
        id,
        label: t(`print.unitNames.${id}`),
        selected: settings.unit === id,
        onselect: () => set({ unit: id }),
      })),
    ]);
  }

  const carriedItem = $derived(
    carried.key ? desk.doc.items.find((item) => item.key === carried.key) : null,
  );

  // Visible page window for instant 500-photo scrolling.
  const pageIndices = $derived(Array.from({ length: pageCount }, (_, i) => i));
  const isPageLive = (index) => (overview ? nearSheets.has(index) : Math.abs(index - safePage) <= WINDOW_RADIUS);

  async function addPhotosEmpty() {
    try {
      const paths = await invoke('select_photo_files');
      if (paths?.length) addPhotos(paths.map((path) => ({ path })));
    } catch (error) {
      showToast(String(error), 'error');
    }
  }
</script>

{#if desk.open && settings}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div class="print-overlay" role="presentation" onkeydown={handleKeyDown}>
    <div
      bind:this={modalEl}
      class="print-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="print-workspace-title"
      data-shortcut-context="print"
      tabindex="-1"
    >
      <!-- Top Bar -->
      <header class="print-header">
        <div class="head-start">
          <MenuIcon name="print" size={18} />
          <h2 id="print-workspace-title">{t('print.workspaceTitle')}</h2>
          {#if desk.job?.name}
            <span class="job-chip">{desk.job.name}</span>
          {/if}
          <div class="undo-group">
            <button
              type="button"
              class="tool-btn"
              disabled={!desk.past.length || Boolean(progress)}
              title={t('shortcuts.actions.undo')}
              aria-label={t('shortcuts.actions.undo')}
              onclick={undo}
            >
              <MenuIcon name="undo" size={14} />
            </button>
            <button
              type="button"
              class="tool-btn"
              disabled={!desk.future.length || Boolean(progress)}
              title={t('shortcuts.actions.redo')}
              aria-label={t('shortcuts.actions.redo')}
              onclick={redo}
            >
              <MenuIcon name="redo" size={14} />
            </button>
          </div>
        </div>

        <div class="head-center">
          {#if pageCount > 1}
          <div class="nav-group">
            <button type="button" class="tool-btn" disabled={safePage === 0} aria-label={t('print.firstPage')} onclick={() => void jumpToPage(0)}>
              <MenuIcon name="first" size={13} />
            </button>
            <button type="button" class="tool-btn" disabled={safePage === 0} aria-label={t('workbench.previous')} onclick={() => void jumpToPage(safePage - 1)}>
              <MenuIcon name="chevron-left" size={13} />
            </button>
            <span class="page-indicator">{t('workbench.page', { page: safePage + 1, pages: pageCount })}</span>
            <button type="button" class="tool-btn" disabled={safePage >= pageCount - 1} aria-label={t('workbench.next')} onclick={() => void jumpToPage(safePage + 1)}>
              <MenuIcon name="chevron-right" size={13} />
            </button>
            <button type="button" class="tool-btn" disabled={safePage >= pageCount - 1} aria-label={t('print.lastPage')} onclick={() => void jumpToPage(pageCount - 1)}>
              <MenuIcon name="last" size={13} />
            </button>
          </div>

          <PillSwitch
            label={t('print.viewMode')}
            options={[
              { id: false, label: t('print.viewPages') },
              { id: true, label: t('print.viewOverview') },
            ]}
            value={overview}
            onchange={(value) => (overview = value)}
          />
          {/if}

          <div class="zoom-group">
            <button type="button" class="zoom-pill" class:active={!overview && zoomMode === 'fit'} onclick={() => { overview = false; zoomMode = 'fit'; }}>
              {t('print.zoomFit')}
            </button>
            <button type="button" class="zoom-pill" class:active={!overview && zoomMode === '100'} onclick={() => { overview = false; zoomMode = '100'; }}>
              {t('print.zoomActual')}
            </button>
            <button type="button" class="tool-btn" aria-label={t('print.zoomOut')} onclick={() => zoomBy(0.8)}>
              <MenuIcon name="zoom-out" size={13} />
            </button>
            <span class="zoom-readout">{zoomPercent}%</span>
            <button type="button" class="tool-btn" aria-label={t('print.zoomIn')} onclick={() => zoomBy(1.25)}>
              <MenuIcon name="zoom-in" size={13} />
            </button>
          </div>
        </div>

        <div class="head-end">
          <Button variant="ghost" size="sm" onclick={openViewMenu}>
            <MenuIcon name="view" size={14} />
            {t('print.view')}
          </Button>
          {#if proofLut}
            <span class="proof-chip">{t('print.softProofActive')}</span>
          {/if}
          <CloseButton label={t('common.close')} disabled={Boolean(progress) || choosing} onclick={closePrint} />
        </div>
      </header>

      <!-- Main 3-Column Workspace -->
      <div class="print-body">
        <PrintLayoutsRail bind:savedLayouts bind:savedJobs />

        <div class="center-col">
          <!-- Contextual Bar for Package / Free Page / Selected Crop -->
          {#if settings.kind === 'package'}
            <div class="desk-bar">
              <div class="bar-group">
                <span class="bar-label">{t('print.addPrintSize')}</span>
                {#each PRINT_SIZES as [w, h] (`${w}x${h}`)}
                  <button type="button" class="size-chip" onclick={() => addPackagePrint(w, h)}>
                    {w / 10}×{h / 10}
                  </button>
                {/each}
              </div>
              <div class="bar-group">
                {#if overlapping.size > 0}
                  <span class="warn-chip">{t('print.overlapWarning', { count: overlapping.size })}</span>
                {/if}
                <Button size="sm" variant="ghost" onclick={autoArrangePackage}>{t('print.autoArrange')}</Button>
                {#if selectedPlace}
                  <Button size="sm" variant="ghost" onclick={rotateSelectedPlace}>
                    <MenuIcon name="turn" size={13} />
                  </Button>
                  <Button size="sm" variant="ghost" onclick={removeSelectedPlace}>
                    <MenuIcon name="remove" size={13} />
                  </Button>
                {/if}
              </div>
            </div>
          {:else if settings.kind === 'free'}
            <div class="desk-bar">
              <div class="bar-group">
                <Button size="sm" variant="ghost" onclick={addFreeCell}>
                  <MenuIcon name="add" size={13} />
                  {t('print.addCell')}
                </Button>
                <Button size="sm" variant="ghost" onclick={addExtraPage}>{t('print.addPage')}</Button>
                {#if selectedPlace}
                  <Button size="sm" variant="ghost" onclick={duplicateSelectedPlace} title={t('print.duplicateCell')}>
                    <MenuIcon name="copy" size={13} />
                  </Button>
                  <Button size="sm" variant="ghost" onclick={rotateSelectedPlace} title={t('print.rotate90')}>
                    <MenuIcon name="turn" size={13} />
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    selected={selectedPlace.locked}
                    onclick={toggleLockSelectedPlace}
                    title={t('print.lockAspect')}
                  >
                    <MenuIcon name="lock" size={13} />
                  </Button>
                  <Button size="sm" variant="ghost" onclick={() => shiftLayer(1)}>{t('print.bringForward')}</Button>
                  <Button size="sm" variant="ghost" onclick={() => shiftLayer(-1)}>{t('print.sendBackward')}</Button>
                  <Button size="sm" variant="ghost" onclick={removeSelectedPlace} title={t('print.removeCell')}>
                    <MenuIcon name="remove" size={13} />
                  </Button>
                {/if}
              </div>
              {#if overlapping.size > 0}
                <span class="warn-chip">{t('print.overlapWarning', { count: overlapping.size })}</span>
              {/if}
            </div>
          {/if}

          {#if selectedCell?.item && selectedCell.placed.filled}
            <div class="crop-bar">
              <span class="bar-label">{photoName(selectedCell.item.asset)}</span>
              <div class="crop-slider">
                <RangeSlider
                  label={t('print.cropZoom')}
                  inline
                  quiet
                  min={100}
                  max={400}
                  step={5}
                  suffix="%"
                  value={Math.round((selectedCell.crop?.zoom ?? 1) * 100)}
                  oninput={(pct) =>
                    changeCrop(selectedCell, ({ crop }) => ({ crop: { ...normalizeCrop(crop), zoom: pct / 100 } }), `zoom-${selectedCell.id}`)}
                  onchange={endGesture}
                />
              </div>
              <Button size="sm" variant="ghost" onclick={() => changeCrop(selectedCell, () => ({ fill: false }))}>
                {t('print.fit')}
              </Button>
              <Button size="sm" variant="ghost" onclick={() => changeCrop(selectedCell, () => ({ crop: normalizeCrop() }))}>
                {t('print.resetCrop')}
              </Button>
            </div>
          {/if}

          {#if failures.length}
            <div class="failures-banner" role="status">
              <div class="failures-head">
                <strong>{t('print.failed', { count: failures.length })}</strong>
                <button type="button" class="dismiss-btn" onclick={() => (failures = [])}>{t('common.close')}</button>
              </div>
              <ul>
                {#each failures as item, idx (idx)}
                  <li><b>{basename(item.photo)}</b> — {item.error}</li>
                {/each}
              </ul>
            </div>
          {/if}

          <!-- Center Sheet Table -->
          <div class="desk" class:overview bind:this={deskEl} use:wheelZoom={{ onzoom: (factor, event) => void zoomBy(factor, event) }} onscroll={handleDeskScroll}>
            {#if desk.printed.length === 0}
              <div class="empty-stage">
                <MenuIcon name="print" size={28} />
                <h3>{t('print.emptyTitle')}</h3>
                <div class="empty-actions">
                  {#if desk.doc.items.length > 0}
                    <Button variant="primary" onclick={() => setPrinted(desk.doc.items.map((item) => item.key), true)}>
                      {t('print.includeAll')}
                    </Button>
                  {/if}
                  <Button variant="secondary" onclick={addPhotosEmpty}>{t('print.addPhotos')}</Button>
                </div>
              </div>
            {:else}
              <div class="sheets-wrap" class:overview-grid={overview}>
                {#each pageIndices as number (number)}
                  <div class="sheet-slot" data-sheet-page={number} use:watchNear={number}>
                    {#if isPageLive(number)}
                      <PrintTablePage
                        {number}
                        scale={sheetScale}
                        {about}
                        plate={plateUrl}
                        {overlapping}
                        dense={overview}
                        {toneFilter}
                        proofUrl={proofLut ? getProofedUrl : null}
                        onphotomenu={openCellMenu}
                        onopen={(pageNum) => {
                          overview = false;
                          void jumpToPage(pageNum);
                        }}
                      />
                    {:else}
                      <div
                        class="sheet-placeholder"
                        style:width={`${page.width * sheetScale}px`}
                        style:height={`${page.height * sheetScale}px`}
                      ></div>
                    {/if}
                    {#if pageCount > 1}
                      <span class="sheet-num">{t('workbench.page', { page: number + 1, pages: pageCount })}</span>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}
          </div>

          <PrintPhotoTray onfocusphoto={focusPhoto} ondropphoto={dropPhotoFromTray} />
        </div>

        <PrintControlsPanel {provable} onplateasset={(ref) => void ensurePlateAsset(ref)} />
      </div>

      <!-- Informative Footer -->
      <footer class="print-footer">
        <div class="footer-summary">
          <strong dir="auto">
            {t('print.summary', {
              photos: counted('photo', desk.printed.length),
              pages: counted('page', desk.printed.length ? pageCount : 0),
            })}
          </strong>
          <span dir="auto">{paperLabel} {t(settings.paper.landscape ? 'print.landscape' : 'print.portrait').toLowerCase()}</span>
        </div>
        {#if lowDpiCount > 0}
          <span class="dpi-warn">{t('print.lowDpiSummary', { count: lowDpiCount })}</span>
        {/if}

        {#if progress}
          <div class="footer-progress">
            <div class="progress-text">
              <strong>{t(`print.stages.${progress.stage}`)}</strong>
              <span class="progress-file">{progress.currentFile}</span>
              {#if progress.secondsLeft > 0}
                <span>{t('catalog.transferRemaining', { time: formatMinutesSeconds(progress.secondsLeft) })}</span>
              {/if}
              <span>{progress.completed} / {progress.total}</span>
            </div>
            <div
              class="progress-track"
              class:starting={!progress.completed}
              role="progressbar"
              aria-label={t(`print.stages.${progress.stage}`)}
              aria-valuenow={progress.completed}
              aria-valuemax={progress.total}
            >
              <div class="progress-fill" style:width={progress.completed ? `${(progress.completed / progress.total) * 100}%` : null}></div>
            </div>
          </div>
          <div class="footer-actions">
            <Button variant="secondary" disabled={cancelling} onclick={stopOutput}>{t('common.cancel')}</Button>
          </div>
        {:else}
          <div class="footer-actions">
            <Button variant="ghost" disabled={choosing} onclick={closePrint}>{t('common.cancel')}</Button>
            <Button
              variant="secondary"
              disabled={choosing || desk.printed.length === 0}
              onclick={() => void executeOutput('jpeg')}
            >
              {t('print.saveJpeg')}
            </Button>
            <Button
              variant="secondary"
              disabled={choosing || desk.printed.length === 0}
              onclick={() => void executeOutput('pdf')}
            >
              {t('print.savePdf')}
            </Button>
            <Button
              variant="primary"
              disabled={choosing || desk.printed.length === 0}
              onclick={() => void executeOutput('print')}
            >
              <MenuIcon name="print" size={14} />
              {t('print.print')}
            </Button>
          </div>
        {/if}
      </footer>
    </div>
  </div>

  {#if carriedItem}
    {@const ghostUrl = photoUrl(carriedItem, 120)}
    <div class="drag-ghost" style:transform={`translate3d(${carried.x + 12}px, ${carried.y + 12}px, 0)`}>
      {#if ghostUrl}<img src={ghostUrl} alt="" />{/if}
      <span>{photoName(carriedItem.asset)}</span>
    </div>
  {/if}
{/if}

<style>
  .print-overlay {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 2);
    display: grid;
    place-items: center;
    padding: var(--space-sm);
    background: var(--modal-scrim);
  }
  .print-modal {
    display: grid;
    width: min(calc(var(--space-xl) * 72), calc(100vw - var(--space-lg)));
    height: min(calc(var(--space-xl) * 44), calc(100vh - var(--space-lg)));
    grid-template-rows: auto minmax(0, 1fr) auto;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
    color: var(--text);
    font-family: var(--mono);
    overflow: hidden;
  }
  .print-header,
  .print-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-md);
    padding: var(--space-xs) var(--space-md);
    background: var(--bg-elevated);
  }
  .print-header {
    border-bottom: 1px solid var(--border);
  }
  .print-footer {
    border-top: 1px solid var(--border);
    padding-block: var(--space-sm);
  }
  .head-start,
  .head-center,
  .head-end,
  .undo-group,
  .nav-group,
  .zoom-group {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
  }
  .head-start h2 {
    margin: 0;
    color: var(--text-bright);
    font: 700 var(--fs-md) / 1.2 var(--mono);
  }
  .job-chip,
  .proof-chip {
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--primary-border);
    border-radius: var(--radius-pill);
    background: var(--primary-bg);
    color: var(--text-bright);
    font: 600 var(--fs-3xs) / 1.1 var(--mono);
  }
  .tool-btn {
    display: grid;
    place-items: center;
    width: var(--hit-min);
    height: var(--hit-min);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text);
    cursor: pointer;
  }
  .tool-btn:hover:not(:disabled) {
    border-color: var(--border-light);
    background: var(--surface-hover);
    color: var(--text-bright);
  }
  .tool-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .page-indicator,
  .zoom-readout {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .zoom-pill {
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 600 var(--fs-3xs) / 1.2 var(--mono);
    cursor: pointer;
  }
  .zoom-pill.active {
    border-color: var(--border-light);
    background: var(--bg-elevated);
    color: var(--text-bright);
  }
  .print-body {
    display: grid;
    min-height: 0;
    grid-template-columns:
      minmax(calc(var(--space-xl) * 6.5), calc(var(--space-xl) * 7.5))
      minmax(0, 1fr)
      minmax(calc(var(--space-xl) * 8.2), calc(var(--space-xl) * 9.5));
  }
  .center-col {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--bg);
  }
  .desk-bar,
  .crop-bar {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    padding: var(--space-2xs) var(--space-sm);
    border-bottom: 1px solid var(--border);
    background: var(--bg-subtle);
  }
  .bar-group {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2xs);
  }
  .bar-label {
    color: var(--text-muted);
    font: 700 var(--fs-3xs) / 1.2 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .size-chip {
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    color: var(--text);
    font: 600 var(--fs-3xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }
  .size-chip:hover {
    border-color: var(--primary-border);
    background: var(--primary-bg);
    color: var(--text-bright);
  }
  .warn-chip,
  .dpi-warn {
    padding: var(--space-3xs) var(--space-xs);
    border: 1px var(--warning-border-style) var(--warning);
    border-radius: var(--radius-sm);
    background: var(--warning-bg);
    color: var(--warning);
    font: 700 var(--fs-3xs) / 1.1 var(--mono);
  }
  .crop-slider {
    width: calc(var(--space-xl) * 6);
  }
  .failures-banner {
    max-height: 8rem;
    overflow-y: auto;
    padding: var(--space-xs) var(--space-sm);
    border-bottom: 1px solid var(--error-border);
    background: var(--error-bg);
    font-size: var(--fs-xs);
  }
  .failures-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    color: var(--error);
  }
  .dismiss-btn {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text-muted);
    font: 600 var(--fs-3xs) / 1 var(--mono);
    cursor: pointer;
  }
  .failures-banner ul {
    margin: var(--space-3xs) 0 0;
    padding: 0;
    color: var(--text);
    list-style: none;
  }
  .desk {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: var(--space-lg);
    background: var(--bg);
  }
  .sheets-wrap {
    display: flex;
    flex-direction: column;
    align-items: safe center;
    gap: var(--space-xl);
    min-height: 100%;
    justify-content: safe center;
  }
  .sheets-wrap.overview-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 5.2), 1fr));
    align-items: start;
    justify-items: center;
    gap: var(--space-lg);
  }
  .sheet-slot {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-xs);
    padding-block-end: var(--space-xl);
  }
  .sheet-placeholder {
    background: var(--bg-elevated);
    border: 1px solid var(--border);
  }
  .sheet-num {
    color: var(--text-muted);
    font: 600 var(--fs-3xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .empty-stage {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    height: 100%;
    min-height: calc(var(--space-xl) * 6);
    color: var(--text-muted);
  }
  .empty-stage h3 {
    margin: 0;
    color: var(--text-bright);
    font: 600 var(--fs-sm) / 1.3 var(--mono);
  }
  .empty-actions {
    display: flex;
    gap: var(--space-xs);
  }
  .footer-summary {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .footer-summary strong {
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .footer-summary span {
    color: var(--text-muted);
    font: 500 var(--fs-xs) / 1.2 var(--mono);
  }
  .footer-progress {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-3xs);
    max-width: calc(var(--space-xl) * 12);
  }
  .progress-text {
    display: flex;
    gap: var(--space-sm);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .progress-text strong {
    color: var(--text-bright);
    font-weight: 700;
  }
  .progress-file {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .progress-track {
    height: var(--space-3xs);
    background: var(--progress-track-bg);
    overflow: hidden;
  }
  .progress-fill {
    height: 100%;
    background: var(--primary);
    transition: width var(--dur-fast) var(--ease-out);
  }
  .progress-track.starting .progress-fill {
    width: 38%;
    animation: progress-sweep 1.1s var(--ease-out) var(--loop);
  }
  @keyframes progress-sweep {
    from {
      transform: translateX(-105%);
    }
    to {
      transform: translateX(280%);
    }
  }
  .footer-actions {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    flex: none;
  }
  .drag-ghost {
    position: fixed;
    top: 0;
    left: 0;
    z-index: var(--z-modal);
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--primary);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    box-shadow: var(--tooltip-shadow);
    color: var(--text-bright);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    pointer-events: none;
  }
  .drag-ghost img {
    width: var(--space-lg);
    height: var(--space-lg);
    object-fit: cover;
    border-radius: var(--radius-sm);
  }
  @media (max-width: 84rem) {
    .print-body {
      grid-template-columns:
        minmax(calc(var(--space-xl) * 6.4), calc(var(--space-xl) * 7.0))
        minmax(0, 1fr)
        minmax(calc(var(--space-xl) * 8.1), calc(var(--space-xl) * 8.8));
    }
    .head-center {
      gap: var(--space-2xs);
    }
  }
</style>
