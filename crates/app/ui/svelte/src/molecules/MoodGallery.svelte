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
  import { builtinCover } from '../lib/builtin-covers.js';
  import { canApplyInDevelop } from '../lib/develop-style.js';
  import { groupStylesForPanel } from '../lib/style-panel.js';
  import { fileSrc, isCoverImagePath } from '../lib/styles-bridge.js';

  // The gallery's categories in nav order; the way into the gallery shows the same ones. In
  // black and white the films alone.
  const CATEGORIES = [
    ['alterego', 'styles.sidebarAlterEgo'],
    ['films', 'workbench.films'],
    ['community', 'styles.sidebarCommunity'],
  ];
  // The same three where a narrow rail has no room for their full names.
  const SHORT_NAMES = {
    alterego: 'mood.galleryOpen.alterEgo',
    films: 'mood.galleryOpen.films',
    community: 'mood.galleryOpen.essentials',
  };
  export const galleryCategories = (monochrome) =>
    monochrome ? CATEGORIES.filter(([key]) => key === 'films') : CATEGORIES;

  // The styles of the two style categories: the photographer's alter egos, and the essentials
  // (RedLnx's own and the imported ones). `packs` holds the essentials pack by pack; the
  // imported styles that name no pack share one.
  export function galleryStyles(packs) {
    const grouped = groupStylesForPanel(packs || []);
    const essentials = [
      { id: 'builtin', labelKey: 'styles.sidebarCommunity', styles: grouped.builtins.map((row) => row.style) },
    ];
    const loose = { id: 'imported', labelKey: 'manualEdit.stylePacks.provenanceImported', styles: [] };
    for (const group of grouped.groups.filter((group) => group.imported)) {
      if (group.styles.every((style) => style.is_pack_default)) loose.styles.push(...group.styles);
      else essentials.push({ id: group.id, name: group.name, styles: group.styles });
    }
    const shownPacks = [...essentials, loose]
      .map((pack) => ({ ...pack, styles: pack.styles.filter(canApplyInDevelop) }))
      .filter((pack) => pack.styles.length);
    return {
      alterego: grouped.groups.filter((group) => !group.imported).flatMap((group) => group.styles).filter(canApplyInDevelop),
      community: shownPacks.flatMap((pack) => pack.styles),
      packs: shownPacks,
    };
  }

  export function styleCover(style, covers) {
    const bundled = builtinCover(style);
    if (bundled) return bundled.src;
    const persisted = style?.preview_image_path;
    const path = isCoverImagePath(persisted) ? persisted : covers?.[style?.id];
    return isCoverImagePath(path) ? fileSrc(path) : null;
  }
</script>

<script>
  // Mood gallery in the styles drawer's order (alter egos, essentials, films), three per row.
  // Below: what is applied and how strong; a film's amount moves the active film, a style
  // applies at the amount set when clicked.
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import GroupHead from '../atoms/GroupHead.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import StyleSlab from '../atoms/StyleSlab.svelte';
  import Tooltip from '../atoms/Tooltip.svelte';
  import { onDestroy } from 'svelte';
  import LookCarousel from '../LookCarousel.svelte';
  import SidebarSearch from './SidebarSearch.svelte';
  import StyleSignature from './StyleSignature.svelte';
  import Slider from '../Slider.svelte';
  import { adjustedPhotos, applyPhaseLabel, cancelBatchApply, invoke, showToast } from '../lib/batch-bridge.js';
  import { openContextMenu } from '../lib/context-menu.svelte.js';
  import { provenanceKey } from '../lib/develop-style.js';
  import { isFilmstripCopy } from '../lib/filmstrip-scope.js';
  import { bumpLibraryData } from '../lib/library/library-filter.svelte.js';
  import {
    GRADING_COLORS,
    GRADING_RATINGS,
    RATING_OPS,
    formatRatingFilter,
    ratingFacetsFor,
    ratingOpOf,
    ratingValueOf,
  } from '../lib/library/library-grading.js';
  import { isEditablePhoto } from '../lib/library/photo-menu.js';
  import { manualEdit, manualEditStore } from '../lib/store-bridge.js';
  import { runStyleBatch, undoStyleBatch } from '../lib/style-batch.js';
  import { coreStore, onStylesData, styleGenreKey, t } from '../lib/styles-bridge.js';
  import {
    resetTrayFilter,
    setTrayRating,
    toggleTrayFilter,
    trayFilter,
    trayFilterActive,
  } from '../lib/tray-filter.svelte.js';
  import { trayScope } from '../lib/tray-scope.svelte.js';
  import { traySelectionAssets } from '../lib/tray-selection.svelte.js';
  import { flushDevelopAutosave } from '../../features/manual-edit/autosave.js';

  // `activeStyle` is the style applied to the open photo ({ id, name }), `category` the one
  // shown: unset, the alter egos, or the essentials when the photographer has none yet.
  // `everyFilm` lists the films of both kinds; `active` and `revision` are the film list's
  // (on screen, and changed by an import). `onintensity` hears the amount moved under a
  // style that is on the photo; `detail` draws between the list and the bar, told the
  // category shown. `narrow` is a rail too thin for three slabs a row and the full names.
  let {
    monochrome = false,
    narrow = false,
    everyFilm = false,
    active = true,
    revision = 0,
    activeStyle = null,
    disabled = false,
    category = $bindable(null),
    onstyle,
    onfilm,
    onintensity,
    onclear,
    detail,
  } = $props();

  const BLACK_AND_WHITE = 't3mujin/black-and-white-';
  const isMonochromeFilm = (key) => key.startsWith(BLACK_AND_WHITE);
  const isColourFilm = (key) => !key.startsWith(BLACK_AND_WHITE);

  let version = $state(0);
  $effect(() => onStylesData(() => (version += 1)));
  const styles = $derived.by(() => {
    void version;
    return galleryStyles($coreStore.packs);
  });

  const categories = $derived(galleryCategories(monochrome));
  const shown = $derived(
    monochrome ? 'films' : (category ?? (styles.alterego.length || !($coreStore.packs || []).length ? 'alterego' : 'community')),
  );

  // From this many styles on, a category offers a search.
  const SEARCH_FROM = 8;
  let query = $state('');
  let foldedPacks = $state([]);
  const needle = $derived(query.trim().toLocaleLowerCase());
  const searchable = $derived(shown !== 'films' && styles[shown].length >= SEARCH_FROM);
  const matching = (list, packName = '') =>
    !needle || !searchable || packName.toLocaleLowerCase().includes(needle)
      ? list
      : list.filter((style) => String(style.name || '').toLocaleLowerCase().includes(needle));
  // What the category lists under its heads, the packs a search leaves empty out.
  const shownGroups = $derived.by(() => {
    if (shown === 'films') return [];
    const groups = shown === 'alterego'
      ? [{ id: 'alterego', name: t('styles.sidebarAlterEgo'), styles: styles.alterego }]
      : styles.packs.map((pack) => ({ ...pack, name: pack.name ?? t(pack.labelKey) }));
    return groups
      .map((group) => ({ ...group, styles: matching(group.styles, group.id === 'alterego' ? '' : group.name) }))
      .filter((group) => group.styles.length);
  });

  function foldPack(id) {
    foldedPacks = foldedPacks.includes(id) ? foldedPacks.filter((entry) => entry !== id) : [...foldedPacks, id];
  }

  // The film on the photo, named by the carousel that lists the films.
  let film = $state({ key: '', name: '' });
  const filmAmount = $derived(Math.round(($manualEditStore.adjustments?.look_pack_amount ?? 1) * 100));
  // The amount under the pointer, until the photo holds it.
  let filmDrag = $state(null);
  $effect(() => {
    void filmAmount;
    void film.key;
    filmDrag = null;
  });
  let styleIntensity = $state(100);

  const onFilms = $derived(shown === 'films');
  const activeName = $derived(onFilms ? film.name : (activeStyle?.name ?? ''));
  const intensityOff = $derived(disabled || (onFilms && !film.key));

  const BATCH_RAW_KINDS = new Set(['raw', 'dng']);
  const openPath = $derived($manualEditStore.photoPath || null);
  const activeStyleObj = $derived(
    activeStyle?.id
      ? [...styles.alterego, ...styles.community].find((style) => style.id === activeStyle.id) || null
      : null,
  );
  const markedAssets = $derived.by(() => {
    const seen = new Set();
    const out = [];
    for (const asset of traySelectionAssets()) {
      if (!isEditablePhoto(asset) || isFilmstripCopy(asset) || !asset.path || seen.has(asset.path)) continue;
      seen.add(asset.path);
      out.push(asset);
    }
    return out;
  });
  const hasMarkedBatch = $derived(
    markedAssets.length > 1 || (markedAssets.length === 1 && markedAssets[0].path !== openPath),
  );
  const batchCount = $derived(hasMarkedBatch ? markedAssets.length : trayScope.total);
  const filterOn = $derived(trayFilterActive());
  const hasBatchTarget = $derived(hasMarkedBatch || trayScope.total > 1 || filterOn);
  // An imported style made of a colour table lives in this session alone: no
  // develop can hold it for the other photos.
  const isSessionOnly = (style) => style.is_imported && Number(style.collection_variant_count || 0) > 0;
  const canBatchStyle = $derived(!onFilms && Boolean(activeStyleObj && !isSessionOnly(activeStyleObj)) && hasBatchTarget);
  // A preset goes on each photo's own develop: nothing to balance first, and
  // nothing of theirs is started over.
  const batchesPreset = $derived(Boolean(activeStyleObj?.is_imported));
  const canBatchFilm = $derived(onFilms && Boolean(film.key) && hasBatchTarget);
  const canBatch = $derived(canBatchStyle || canBatchFilm);
  const batchActionLabel = $derived(
    hasMarkedBatch
      ? t('manualEdit.stylePacks.applyToSelected', { count: batchCount })
      : trayScope.filtered
        ? t('manualEdit.stylePacks.applyToFiltered', { count: batchCount })
        : t('manualEdit.stylePacks.applyToAll', { count: batchCount }),
  );

  let batchRatingOp = $state('gte');

  function openBatchFilterMenu(event) {
    const anchor = event.currentTarget;
    const quick = trayFilter.enabled ? trayFilter.quick : {};
    const activeRating = ratingValueOf(quick);
    const activeOp = activeRating !== null ? ratingOpOf(quick) : batchRatingOp;
    const activeColor = Number(quick.color_label || 0);
    openContextMenu(
      { currentTarget: anchor, preventDefault() {}, stopPropagation() {} },
      [
        [
          {
            id: 'filter-pick',
            icon: 'pick',
            label: t('catalog.quickPick'),
            selected: quick.pick === true,
            onselect: () => toggleTrayFilter('pick', true),
          },
          {
            id: 'filter-reject',
            icon: 'reject',
            label: t('catalog.quickReject'),
            selected: quick.reject === true,
            onselect: () => toggleTrayFilter('reject', true),
          },
        ],
        [
          {
            id: 'filter-rating-op',
            kind: 'chips',
            label: t('catalog.ratingOp'),
            items: RATING_OPS.map((op) => ({
              key: op.key,
              label: t(op.labelKey),
              text: op.symbol,
              selected: activeOp === op.key,
            })),
            onpick: (key) => {
              if (!key) return;
              batchRatingOp = key;
              if (activeRating !== null) setTrayRating(key, activeRating);
              openBatchFilterMenu({ currentTarget: anchor });
            },
          },
          {
            id: 'filter-rating',
            kind: 'chips',
            label: t('catalog.gradingRatings'),
            items: GRADING_RATINGS.filter((value) => value > 0).map((value) => ({
              key: String(value),
              label: formatRatingFilter(ratingFacetsFor(activeOp, value), t),
              glyph: { kind: 'rating', value: 1 },
              selected: activeRating === value,
            })),
            onpick: (key) => {
              const stars = Number(key);
              batchRatingOp = activeOp;
              setTrayRating(activeOp, activeRating === stars ? null : stars);
            },
          },
          {
            id: 'filter-color',
            kind: 'chips',
            label: t('catalog.gradingColors'),
            items: GRADING_COLORS.filter((color) => color.value > 0).map((color) => ({
              key: String(color.value),
              label: t('catalog.gradingColor', { name: color.name }),
              glyph: { kind: 'color', value: color.value, tone: color.token },
              selected: activeColor === color.value,
            })),
            onpick: (key) => toggleTrayFilter('color_label', Number(key)),
          },
        ],
        filterOn && [
          {
            id: 'filter-clear',
            icon: 'clear-selection',
            label: t('catalog.filtersClear'),
            onselect: () => resetTrayFilter(),
          },
        ],
      ],
    );
  }

  let balanceFirst = $state(false);
  const uniform = $derived(balanceFirst && !batchesPreset);
  let batchBusy = $state(false);
  let batchCancelling = $state(false);
  let batchProgress = $state(null);
  let batchApplied = $state(null);
  let batchUndoBusy = $state(false);

  async function resolveBatchAssets() {
    if (hasMarkedBatch) return markedAssets;
    if (typeof trayScope.resolveAll === 'function') return (await trayScope.resolveAll()) || [];
    return [];
  }

  const rawPathsOf = (assets) =>
    assets.filter((asset) => !asset.kind || BATCH_RAW_KINDS.has(asset.kind)).map((asset) => asset.path).filter(Boolean);
  // The open photo already carries this style in the editor; leaving it out
  // avoids an autosave racing the sidecar write, except under set-match where
  // it belongs to the group and is synced back from the committed plan.
  const runPathsOf = (rawPaths) => (uniform ? rawPaths : rawPaths.filter((path) => path !== openPath));

  // The photos of the batch that already have adjustments, read on screen when
  // the batch changes and again after each batch; the count leaves out the
  // photos the batch does not write.
  let adjustedPaths = $state([]);
  $effect(() => {
    const reading = active && canBatchStyle && !batchesPreset && !batchBusy;
    void batchCount;
    void markedAssets;
    void trayScope.resolveAll;
    adjustedPaths = [];
    if (!reading) return;
    let current = true;
    resolveBatchAssets()
      .then((assets) => {
        const paths = rawPathsOf(assets);
        return paths.length ? adjustedPhotos(paths) : [];
      })
      .then((paths) => {
        if (current) adjustedPaths = paths;
      })
      .catch((error) => console.warn('adjusted photos not read', error));
    return () => (current = false);
  });
  const batchAdjusted = $derived(runPathsOf(adjustedPaths).length);

  async function applyBatch() {
    if (batchBusy || disabled || !canBatch) return;
    batchBusy = true;
    batchCancelling = false;
    batchApplied = null;
    batchProgress = { completed: 0, total: batchCount };
    try {
      if (onFilms) settleFilm();
      if (manualEdit.getState().saveState !== 'saved') await flushDevelopAutosave().catch(() => {});
      const targetAssets = await resolveBatchAssets();
      const allPaths = targetAssets.map((asset) => asset.path).filter(Boolean);
      if (onFilms) {
        const includedOpen = Boolean(openPath && allPaths.includes(openPath));
        const otherPaths = openPath ? allPaths.filter((path) => path !== openPath) : allPaths;
        if (!otherPaths.length) {
          showToast(t('post.exportApplied', { style: film.name, count: includedOpen ? 1 : 0 }), 'info');
          return;
        }
        const amount = (filmDrag ?? filmAmount) / 100;
        const receipt = await invoke('mood_write', {
          paths: otherPaths,
          edit: { film: { key: film.key, amount } },
        });
        const appliedCount = Number(receipt?.written || 0) + Number(receipt?.queued || 0) + (includedOpen ? 1 : 0);
        showToast(t('post.exportApplied', { style: film.name, count: appliedCount }), 'success');
        if (receipt?.skipped) showToast(t('mood.skipped', { count: receipt.skipped }), 'info');
        return;
      }

      const rawPaths = rawPathsOf(targetAssets);
      const includedOpen = Boolean(openPath && rawPaths.includes(openPath));
      const runPaths = runPathsOf(rawPaths);
      if (!runPaths.length) {
        showToast(t('catalog.batchNoRaw'), 'warning');
        return;
      }
      batchProgress = { completed: 0, total: runPaths.length };
      const style = activeStyleObj;
      const { plan, report } = await runStyleBatch(
        {
          styleId: style.id,
          styleName: style.name,
          photos: runPaths,
          intensity: styleIntensity,
          uniform,
        },
        {
          onprogress: (progress) => {
            batchProgress = {
              completed: Number(progress.completed || 0),
              total: Number(progress.total || runPaths.length),
              phase: progress.phase || null,
            };
          },
          cancelled: () => batchCancelling,
        },
      );
      if (uniform && includedOpen && manualEdit.getState().photoPath === openPath) {
        const openEntry = plan?.entries?.find((entry) => entry.raw_path === openPath);
        if (openEntry?.verdict?.adjustments) {
          manualEdit.setAdjustments(openEntry.verdict.adjustments, null, manualEdit.ADJUSTMENTS_FROM_DISK);
        }
      }
      bumpLibraryData();
      const totalApplied = Number(report?.applied || 0) + (!uniform && includedOpen ? 1 : 0);
      batchApplied = {
        batchId: report.batch_id,
        count: totalApplied,
        styleName: style.name,
        openPath: includedOpen ? openPath : null,
      };
      showToast(t('post.exportApplied', { style: style.name, count: totalApplied }), 'success');
    } catch (error) {
      if (!batchCancelling) showToast(String(error), 'error');
    } finally {
      batchBusy = false;
      batchCancelling = false;
      batchProgress = null;
    }
  }

  async function cancelBatch() {
    if (!batchBusy || batchCancelling) return;
    batchCancelling = true;
    if (!onFilms) await cancelBatchApply().catch((error) => showToast(String(error), 'error'));
  }

  async function undoBatch() {
    if (!batchApplied?.batchId || batchUndoBusy) return;
    batchUndoBusy = true;
    try {
      const outcome = await undoStyleBatch(batchApplied.batchId);
      if (!outcome.skipped.length) {
        if (batchApplied.openPath && manualEdit.getState().photoPath === batchApplied.openPath) {
          onclear?.();
        }
        bumpLibraryData();
        batchApplied = null;
      }
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      batchUndoBusy = false;
    }
  }

  // The film is written once the hand rests: the slider commits every sample, and a write
  // each would be a history step each.
  const FILM_SETTLE_MS = 200;
  let filmTimer = null;
  let filmPending = null;
  function settleFilm() {
    clearTimeout(filmTimer);
    if (filmPending) onfilm?.(filmPending.key, filmPending.amount);
    filmPending = null;
  }
  let styleTimer = null;
  function setIntensity(value) {
    if (!onFilms) {
      styleIntensity = value;
      clearTimeout(styleTimer);
      if (onintensity && activeStyle) styleTimer = setTimeout(() => onintensity(value), FILM_SETTLE_MS);
      return;
    }
    filmDrag = value;
    filmPending = { key: film.key, amount: value / 100 };
    clearTimeout(filmTimer);
    filmTimer = setTimeout(settleFilm, FILM_SETTLE_MS);
  }
  onDestroy(() => {
    settleFilm();
    clearTimeout(styleTimer);
  });

  // Takes off what is on the photo: the film, or the style through `onclear`.
  function clearActive() {
    if (!onFilms) return void onclear?.();
    clearTimeout(filmTimer);
    filmPending = null;
    onfilm?.(null, 1);
  }

  const intensitySpec = $derived({
    labelKey: 'manualEdit.stylePacks.intensity',
    min: 0,
    max: 100,
    step: 1,
    defaultValue: 100,
    suffix: '%',
    value: onFilms ? (filmDrag ?? filmAmount) : styleIntensity,
    commit: setIntensity,
  });
</script>

<div class="mood-gallery" class:narrow role="group" aria-label={t('mood.gallery')}>
  <nav class="mood-gallery-nav" aria-label={t('manualEdit.stylesDrawer.title')}>
    {#each categories as [key, labelKey] (key)}
      <Button size="sm" variant="ghost" selected={shown === key} aria-pressed={shown === key} title={t(labelKey)} onclick={() => (category = key)}>
        {t(SHORT_NAMES[key])}
      </Button>
    {/each}
  </nav>
  {#if searchable}
    <SidebarSearch bind:value={query} placeholder={t('styles.sidebarSearch')} />
  {/if}
  <section class="mood-gallery-card">
    {#if onFilms}
      <LookCarousel
        include={everyFilm ? null : monochrome ? isMonochromeFilm : isColourFilm}
        {active}
        {revision}
        {disabled}
        onselect={({ key }) => {
          // An amount still waiting belongs to the film being left.
          clearTimeout(filmTimer);
          filmPending = null;
          onfilm?.(key || null, 1);
        }}
        onactive={(active) => (film = active)}
      />
    {:else}
      {#each shownGroups as group (group.id)}
        {@const open = Boolean(needle) || !foldedPacks.includes(group.id)}
        <GroupHead
          label={group.name}
          count={group.styles.length}
          {open}
          ontoggle={shown === 'community' && styles.packs.length > 1 ? () => foldPack(group.id) : null}
        />
        {#if open}
          <div class="mood-gallery-grid">
            {#each group.styles as style (style.id)}
              <StyleSlab
                shape="wide"
                name={style.name}
                cover={styleCover(style, $coreStore.styleCovers)}
                coverPosition={builtinCover(style)?.position}
                genre={styleGenreKey(`${style.genre || ''} ${style.name || ''}`)}
                plain={!style.is_builtin}
                active={activeStyle?.id === style.id}
                {disabled}
                onselect={() => onstyle?.(style, styleIntensity)}
              />
            {/each}
          </div>
        {/if}
      {:else}
        {#if needle}<p class="mood-gallery-none">{t('catalog.browseNoMatches')}</p>{/if}
      {/each}
    {/if}
  </section>
  {#if !onFilms && activeStyleObj}
    <div class="mood-gallery-signature">
      <StyleSignature style={activeStyleObj} provenance={activeStyleObj.provenance_label || t(provenanceKey(activeStyleObj))} />
    </div>
  {/if}
  {@render detail?.(shown)}
  <div class="mood-gallery-bar">
    <span class="mood-gallery-active">
      <small>{t('manualEdit.stylePacks.active')}</small>
      <strong title={activeName || null}>{activeName || t('manualEdit.lookCarousel.none')}</strong>
    </span>
    {#if activeName && (onFilms || onclear)}
      <button
        type="button"
        class="mood-gallery-clear"
        aria-label={t('manualEdit.stylePacks.reset')}
        {disabled}
        onclick={clearActive}
      >
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" /></svg>
      </button>
    {/if}
    <div class="mood-gallery-intensity" class:is-inert={intensityOff} inert={intensityOff}>
      <Slider spec={intensitySpec} variant="develop" />
    </div>
    {#if batchBusy && batchProgress}
      <div class="mood-gallery-batch">
        <div class="mood-gallery-batch-row">
          <span class="mood-gallery-batch-text">
            {onFilms
              ? t('manualEdit.stylePacks.applying')
              : `${applyPhaseLabel(batchProgress.phase)} ${batchProgress.completed}/${batchProgress.total}`}
          </span>
          {#if !onFilms}
            <Button size="sm" variant="ghost" disabled={batchCancelling || batchProgress.phase === 'writing'} onclick={cancelBatch}>{t('common.cancel')}</Button>
          {/if}
        </div>
        {#if !onFilms}
          <span class="mood-gallery-batch-track">
            <i style:width={`${batchProgress.total ? Math.min(100, (batchProgress.completed / batchProgress.total) * 100) : 0}%`}></i>
          </span>
        {/if}
      </div>
    {:else if batchApplied}
      <div class="mood-gallery-batch">
        <div class="mood-gallery-batch-row">
          <span class="mood-gallery-batch-text" title={t('post.exportApplied', { style: batchApplied.styleName, count: batchApplied.count })}>
            {t('post.exportApplied', { style: batchApplied.styleName, count: batchApplied.count })}
          </span>
          <Button size="sm" variant="ghost" disabled={batchUndoBusy} onclick={undoBatch}>{t('post.exportUndo')}</Button>
          <CloseButton label={t('common.close')} onclick={() => (batchApplied = null)} />
        </div>
      </div>
    {:else if canBatch}
      <div class="mood-gallery-batch">
        {#if canBatchStyle && !batchesPreset && batchCount >= 2}
          <Tooltip text={t('post.exportStyleUniformHint')} placement="top">
            <Checkbox label={t('post.exportStyleUniform')} checked={balanceFirst} onchange={(event) => (balanceFirst = event.currentTarget.checked)} />
          </Tooltip>
        {/if}
        {#if canBatchStyle && batchAdjusted}
          {@const adjustedLine = t('post.exportApplyAdjusted', { count: batchAdjusted, total: batchCount })}
          <span class="mood-gallery-batch-text" title={adjustedLine}>{adjustedLine}</span>
        {/if}
        <div class="mood-gallery-batch-action">
          <Button size="sm" variant="primary" block disabled={disabled || batchBusy || batchCount < 1} onclick={applyBatch}>
            {canBatchStyle && batchAdjusted ? t('post.exportApplyOverwrite') : batchActionLabel}
          </Button>
          {#if !hasMarkedBatch}
            <Button
              size="sm"
              variant="ghost"
              selected={filterOn}
              aria-haspopup="menu"
              aria-label={t('catalog.quickFilters')}
              disabled={disabled || batchBusy}
              onclick={openBatchFilterMenu}
            >
              <MenuIcon name="filter" size={14} />
            </Button>
          {/if}
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  /* The list takes what the nav, the detail and the bar leave. */
  .mood-gallery {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
    min-height: 0;
  }
  .mood-gallery > * {
    flex: none;
  }
  .mood-gallery > .mood-gallery-card {
    flex: 1 1 0;
  }
  .mood-gallery.narrow > .mood-gallery-card {
    flex: 0 1 auto;
    max-height: calc(var(--space-xl) * 10);
  }
  /* Manual's category switcher: one row, the three equal. */
  .mood-gallery-nav {
    display: flex;
    gap: var(--space-2xs);
  }
  .mood-gallery-nav :global(button) {
    flex: 1;
    min-width: 0;
    padding-inline: var(--space-2xs);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mood-gallery-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    min-height: 0;
    overflow-y: auto;
    padding: 0 var(--space-xs) var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-subtle);
  }
  /* The card's name stays on top while its slabs scroll under it. */
  .mood-gallery-card :global(.group-head) {
    position: sticky;
    top: 0;
    z-index: 1;
    margin: 0;
    padding-block: var(--space-xs) var(--space-2xs);
    background: var(--bg-subtle);
  }
  .mood-gallery-grid,
  .mood-gallery-card :global(.look-grid) {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-2xs);
  }
  .narrow .mood-gallery-grid,
  .narrow .mood-gallery-card :global(.look-grid) {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .mood-gallery-grid :global(.slab) {
    width: 100%;
  }
  .mood-gallery-none {
    margin: 0;
    padding-top: var(--space-xs);
    color: var(--text-muted);
    font: 500 var(--fs-xs) / 1.4 var(--mono);
  }
  /* Covers cut low, so a card shows several rows at once. */
  .mood-gallery .mood-gallery-card :global(.slab.wide .slab-frame) {
    aspect-ratio: 2 / 1;
  }
  .mood-gallery-bar {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 2fr);
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-subtle);
  }
  .mood-gallery-intensity {
    grid-column: 3;
    min-width: 0;
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  /* In a narrow rail the name takes the row and the amount the one under it. */
  .narrow .mood-gallery-bar {
    grid-template-columns: minmax(0, 1fr) auto;
    gap: var(--space-2xs) var(--space-sm);
  }
  .narrow .mood-gallery-intensity {
    grid-column: 1 / -1;
  }
  .mood-gallery-clear {
    display: grid;
    grid-column: 2;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }
  .mood-gallery-clear:hover:not(:disabled) {
    border-color: var(--border-light);
    color: var(--text-bright);
  }
  .mood-gallery-intensity.is-inert {
    opacity: 0.35;
  }
  .mood-gallery-active {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
    font-family: var(--font-mono);
    text-transform: uppercase;
  }
  .mood-gallery-active small {
    color: var(--text-muted);
    font-size: var(--fs-3xs);
    letter-spacing: var(--track-caps);
  }
  .mood-gallery-active strong {
    overflow: hidden;
    color: var(--text-bright);
    font-size: var(--fs-xs);
    text-transform: none;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mood-gallery-batch {
    grid-column: 1 / -1;
    display: grid;
    gap: var(--space-2xs);
    padding-top: var(--space-xs);
    border-top: 1px solid var(--border);
    min-width: 0;
  }
  .mood-gallery-batch-row {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
  }
  .mood-gallery-batch-action {
    display: flex;
    align-items: stretch;
    gap: var(--space-2xs);
    min-width: 0;
  }
  .mood-gallery-batch-action > :global(.kit-btn.block) {
    flex: 1 1 auto;
    min-width: 0;
  }
  .mood-gallery-batch-action > :global(.kit-btn.ghost.sm) {
    padding-inline: var(--space-xs);
  }
  .mood-gallery-batch-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    font: var(--fs-2xs) / 1.2 var(--font-mono);
    font-variant-numeric: tabular-nums;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mood-gallery-batch-track {
    height: var(--space-3xs);
    overflow: hidden;
    border-radius: var(--radius-pill);
    background: var(--border);
  }
  .mood-gallery-batch-track i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--primary);
    transition: width var(--dur-base) linear;
  }
  .mood-gallery-signature {
    min-width: 0;
  }
</style>
