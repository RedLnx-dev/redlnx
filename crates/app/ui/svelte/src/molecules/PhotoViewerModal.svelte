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
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import ViewerInfoPanel from './ViewerInfoPanel.svelte';
  import ViewerFilmstrip from './ViewerFilmstrip.svelte';
  import ViewerGradingBar from './ViewerGradingBar.svelte';
  import ViewerStage from './ViewerStage.svelte';
  import { untrack } from 'svelte';
  import { portal } from '../lib/portal.js';
  import {
    t,
    libraryPreviewLarge,
    libraryPreviewLargeUrl,
    libraryPreviewFull,
    libraryPreviewFullUrl,
    libraryAssetDetails,
    libraryAssetAvailability,
    previewVariantId,
  } from '../lib/library-bridge.js';
  import { usesFileForZoom } from '../lib/library-preview-store.js';
  import { assetAvailability, setAssetAvailability } from '../lib/library/library-availability.svelte.js';
  import { ViewerZoom } from '../lib/library/viewer-zoom.svelte.js';
  import { isEditablePhoto } from '../lib/library/photo-menu.js';
  import { showOnMap } from '../lib/library/library-view.svelte.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { ensureFavouritePhotos, isFavouritePhoto, toggleFavouritePhoto } from '../lib/library/favourite-photos.svelte.js';
  import { ICONS } from '../../icons.js';

  let {
    open = false,
    items = [],
    index = 0,
    placeholderFor = () => null,
    onclose,
    onnavigate,
    ondevelop,
    onopensimilar,
    onopencollection,
    onopenfacet,
    onopenperson,
    onmore,
    loadingMore = false,
    cullStateFor = null,
    oncullkeep = null,
    onculldrop = null,
    oncullcompare = null,
  } = $props();

  const LOAD_TIMEOUT_MS = 15000;
  const LOAD_RETRY_DELAY_MS = 500;
  const FULL_ZOOM_THRESHOLD = 1.5;
  const INFO_KEY = 'redlnx.viewer.info';

  const zoom = new ViewerZoom();
  // Info sidebar open by default (voce 18); an explicit close persists '0'.
  let infoOpen = $state(sessionStorage.getItem(INFO_KEY) !== '0');
  let details = $state(null);
  let detailsError = $state('');
  let detailsToken = 0;
  let largeRevision = $state(0);
  let fullRevision = $state(0);
  let loading = $state(false);
  let fullLoading = $state(false);
  let errored = $state(false);
  let largeToken = 0;
  let fullToken = 0;
  let viewerRoot = $state(null);

  $effect(() => {
    if (open && viewerRoot) viewerRoot.focus({ preventScroll: true });
  });

  const current = $derived(items[index] ?? null);
  const cullState = $derived(current && cullStateFor ? cullStateFor(current) : null);
  const favourite = $derived(isFavouritePhoto(current?.asset_id));

  $effect(() => {
    if (open) void ensureFavouritePhotos();
  });
  // A missing or offline source says so, with what can be done about it,
  // instead of a preview error and a Retry that can never succeed.
  const unavailable = $derived(
    ['missing', 'offline'].includes(assetAvailability(current)?.state) ? assetAvailability(current).state : '',
  );

  $effect(() => {
    const id = current?.asset_id;
    if (!open || !id) return;
    libraryAssetAvailability([String(id)]).then(setAssetAvailability, () => {});
  });

  function fileAction(mode) {
    const targets = [current];
    onclose?.();
    window.dispatchEvent(new CustomEvent('redlnx:library-file-action', { detail: { mode, targets } }));
  }
  const currentKey = $derived(current ? String(current.variant_id || current.asset_id) : '');
  const placeholder = $derived(current ? placeholderFor(current) : null);
  const largeSrc = $derived.by(() => {
    void largeRevision;
    return current ? libraryPreviewLargeUrl(current.asset_id, previewVariantId(current)) : null;
  });
  const fullSrc = $derived.by(() => {
    void fullRevision;
    return current && usesFileForZoom(current) ? libraryPreviewFullUrl(current.asset_id) : null;
  });
  const displaySrc = $derived(fullSrc ?? largeSrc ?? placeholder);
  const usingPlaceholder = $derived(!fullSrc && !largeSrc);
  const fileName = $derived.by(() => {
    if (!current) return '';
    const base = basename(current.path);
    const copy =
      current.variant_kind && current.variant_kind !== 'master' ? current.variant_label : '';
    return copy ? `${base}, ${copy}` : base;
  });
  // The panel is fetched per photo; grading and name belong to the ROW, so the
  // row's live values win over the fetched copy - otherwise a copy shows the
  // photo's stars and a flag set here never appears until the panel refetches.
  const detailsView = $derived(
    details
      ? {
          ...details,
          rating: current ? current.rating : details.rating,
          pick: current?.pick ?? details.pick,
          reject: current?.reject ?? details.reject,
          color_label: current ? current.color_label : details.color_label,
          variant_kind: current?.variant_kind,
          variant_label: current?.variant_label,
        }
      : null,
  );
  const captureLabel = $derived(
    current?.capture_ts ? String(current.capture_ts).slice(0, 10) : t('catalog.noDate'),
  );
  const canDevelop = $derived(isEditablePhoto(current));
  const developLabel = $derived(t('catalog.viewerDevelop'));
  const developShortcut = $derived(t('catalog.viewerDevelopShortcut'));
  const developRest = $derived.by(() => {
    const label = String(developLabel);
    const shortcut = String(developShortcut);
    return label.toLocaleUpperCase().startsWith(shortcut.toLocaleUpperCase())
      ? label.slice(shortcut.length)
      : label;
  });

  function withTimeout(promise, ms) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('timeout')), ms);
      promise.then(
        (value) => {
          clearTimeout(timer);
          resolve(value);
        },
        (error) => {
          clearTimeout(timer);
          reject(error);
        },
      );
    });
  }

  function delay(ms) {
    return new Promise((resolve) => setTimeout(resolve, ms));
  }

  async function loadWithRetry(factory, label) {
    let request = factory();
    try {
      return await withTimeout(request, LOAD_TIMEOUT_MS);
    } catch (error) {
      console.warn(`[PhotoViewerModal] ${label} load failed; retrying once`, error);
      await delay(LOAD_RETRY_DELAY_MS);
      if (error?.message !== 'timeout') request = factory();
      return withTimeout(request, LOAD_TIMEOUT_MS);
    }
  }

  async function loadLarge(item) {
    const token = ++largeToken;
    loading = true;
    errored = false;
    try {
      await loadWithRetry(
        () => libraryPreviewLarge(item.asset_id, 'interactive', undefined, previewVariantId(item)),
        'large preview',
      );
      if (token !== largeToken) return;
      largeRevision += 1;
    } catch {
      if (token !== largeToken) return;
      errored = true;
    } finally {
      if (token === largeToken) loading = false;
    }
  }

  async function loadFull(item) {
    const token = ++fullToken;
    fullLoading = true;
    try {
      await loadWithRetry(
        () => libraryPreviewFull(item.asset_id, item.path),
        'full zoom preview',
      );
      if (token !== fullToken) return;
      fullRevision += 1;
    } catch {
      if (token !== fullToken) return;
    } finally {
      if (token === fullToken) fullLoading = false;
    }
  }

  function retry() {
    if (current) loadLarge(current);
  }

  function toggleInfo() {
    infoOpen = !infoOpen;
    sessionStorage.setItem(INFO_KEY, infoOpen ? '1' : '0');
  }

  async function loadDetails(item) {
    const token = ++detailsToken;
    detailsError = '';
    try {
      const loaded = await libraryAssetDetails(item.asset_id);
      if (token === detailsToken) details = loaded;
    } catch (error) {
      if (token === detailsToken) {
        details = null;
        detailsError = String(error);
      }
    }
  }

  $effect(() => {
    if (!open || !currentKey || !infoOpen) return;
    untrack(() => {
      const item = current;
      details = details?.asset_id === item.asset_id ? details : null;
      loadDetails(item);
    });
  });

  $effect(() => {
    const key = currentKey;
    if (!open || !key) return;
    untrack(() => {
      zoom.reset();
      fullToken += 1;
      fullLoading = false;
      fullRevision += 1;
      loadLarge(current);
    });
  });

  $effect(() => {
    const scale = zoom.scale;
    if (!open || !current) return;
    untrack(() => {
      if (scale > FULL_ZOOM_THRESHOLD && usesFileForZoom(current) && !fullSrc && !fullLoading) loadFull(current);
    });
  });

  $effect(() => {
    return () => {
      largeToken += 1;
      fullToken += 1;
    };
  });

  function step(delta) {
    const next = index + delta;
    if (next >= 0 && next < items.length) onnavigate?.(next);
  }

  $effect(() => untrack(() => {
    const visible = () => open && Boolean(current);
    const cleanups = [
      registerShortcutHandler('global.dismiss', {
        when: visible,
        run: () => onclose?.(),
      }),
      registerShortcutHandler('cull.previous', {
        when: visible,
        enabled: () => index > 0,
        run: () => step(-1),
      }),
      registerShortcutHandler('cull.next', {
        when: visible,
        enabled: () => index < items.length - 1,
        run: () => step(1),
      }),
      registerShortcutHandler('cull.viewerInfo', {
        when: visible,
        run: toggleInfo,
      }),
      registerShortcutHandler('cull.develop', {
        when: visible,
        enabled: () => Boolean(canDevelop),
        run: () => ondevelop?.(current.path),
      }),
    ];
    return () => cleanups.forEach((cleanup) => cleanup());
  }));
</script>

{#snippet developButton()}
  <Button
    variant="primary"
    size="xl"
    block
    aria-label={`${developLabel} (${developShortcut})`}
    onclick={() => ondevelop?.(current.path)}
  >
    <span class="develop-copy" aria-hidden="true">
      <span class="develop-key">[{developShortcut}]</span><span>{developRest}</span>
    </span>
  </Button>
{/snippet}

{#if open && current}
  <div class="scrim" role="presentation" use:portal onclick={onclose}>
    <div
      class="viewer"
      bind:this={viewerRoot}
      role="dialog"
      aria-modal="true"
      aria-label={fileName}
      data-shortcut-context="cull"
      tabindex="-1"
      onclick={(event) => event.stopPropagation()}
    >
      <header>
        <div>
          <h2>{fileName}</h2>
          <p>{captureLabel}, {index + 1} / {items.length}</p>
        </div>
        <div class="actions">
          {#if current?.asset_id}
            <button
              type="button"
              class="close favourite"
              class:is-favourite={favourite}
              aria-label={t(favourite ? 'catalog.favouriteRemove' : 'catalog.favouriteAdd')}
              aria-pressed={favourite}
              onclick={() => toggleFavouritePhoto(current.asset_id, current.path)}
            >
              <span aria-hidden="true">{@html ICONS.heart(16)}</span>
            </button>
          {/if}
          <button
            type="button"
            class="close"
            class:info-active={infoOpen}
            aria-label={t('catalog.viewerInfo')}
            aria-pressed={infoOpen}
            onclick={toggleInfo}
          >
            <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
              <circle cx="8" cy="8" r="6.4" fill="none" stroke="currentColor" stroke-width="1.4" />
              <path d="M8 7v4M8 4.6v.2" fill="none" stroke="currentColor" stroke-width="1.6" />
            </svg>
          </button>
          <CloseButton label={t('common.close')} onclick={onclose} />
        </div>
      </header>

      <div class="body">
        <ViewerStage
          {zoom}
          src={displaySrc}
          alt={fileName}
          preview={usingPlaceholder}
          placeholder={String(current.kind ?? '').toUpperCase()}
          loading={loading || fullLoading}
          errored={errored && !unavailable}
          canPrev={index > 0}
          canNext={index < items.length - 1}
          onretry={retry}
          onprev={() => step(-1)}
          onnext={() => step(1)}
        >
          {#if unavailable}
            <div class="missing-box" role="alert">
              <strong>{t(unavailable === 'offline' ? 'catalog.viewerOffline' : 'catalog.viewerMissing')}</strong>
              <span>{current.path}</span>
              <div class="missing-actions">
                <Button variant="primary" size="sm" onclick={() => fileAction('relocate')}>{t('catalog.relocateAction')}</Button>
                <Button variant="ghost" size="sm" onclick={() => fileAction('remove')}>{t('catalog.removeCatalogAction')}</Button>
              </div>
            </div>
          {/if}
          {#if canDevelop && !infoOpen && !unavailable}
            <div class="develop-overlay">
              {@render developButton()}
            </div>
          {/if}
        </ViewerStage>

        {#if infoOpen}
          <div class="inspector">
            <ViewerInfoPanel
              details={detailsView}
              error={detailsError}
              onsimilar={(card) => onopensimilar?.(card)}
              oncollection={(collection) => onopencollection?.(collection)}
              onfacet={(request) => onopenfacet?.(request)}
              onperson={(person) => onopenperson?.(person)}
              onmap={(found) => {
                showOnMap(found.longitude, found.latitude);
                onclose?.();
              }}
            />
            {#if canDevelop}
              <div class="develop-route">
                {@render developButton()}
              </div>
            {/if}
          </div>
        {/if}
      </div>

      <div class="tray">
        {#if cullState}
          <div class="cull-tray" role="group" aria-label={t('catalog.smartCull')}>
            <button
              type="button"
              class="cull-tray-btn"
              class:is-active={cullState.kept}
              aria-pressed={cullState.kept}
              onclick={() => oncullkeep?.(current)}
            >
              <svg class="cull-tray-icon" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M3 8.5l3.2 3.2L13 4.8" />
              </svg>
              {t('catalog.smartCullStatusKeep')}
            </button>
            <button
              type="button"
              class="cull-tray-btn"
              class:is-active={!cullState.kept}
              aria-pressed={!cullState.kept}
              onclick={() => onculldrop?.(current)}
            >
              <svg class="cull-tray-icon" viewBox="0 0 16 16" aria-hidden="true">
                <path d="M4 4l8 8M12 4l-8 8" />
              </svg>
              {t('catalog.smartCullDrop')}
            </button>
            {#if cullState.burstSeries && oncullcompare}
              <button
                type="button"
                class="cull-tray-btn"
                onclick={() => oncullcompare(cullState.burstSeries, current.path)}
              >
                {t('catalog.smartCullCompare')}
              </button>
            {/if}
          </div>
        {:else}
          <ViewerGradingBar asset={current} />
        {/if}
        <ViewerFilmstrip {items} {index} {placeholderFor} {onnavigate} {onmore} {loadingMore} />
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 2);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
    animation: viewer-scrim-in var(--dur-fast) var(--ease-out) both;
  }

  .viewer {
    display: grid;
    grid-template-rows: auto 1fr auto;
    width: 100%;
    height: 100%;
    overflow: hidden;
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    font-family: var(--mono);
    animation: viewer-surface-in var(--dur-fast) var(--ease-out) both;
  }

  .viewer:focus {
    outline: none;
  }

  .cull-tray {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-xs);
    padding: var(--space-2xs) var(--space-md) 0;
  }

  .cull-tray-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    min-height: calc(var(--space-lg) + var(--space-2xs));
    padding: var(--space-2xs) var(--space-md);
    background: transparent;
    color: var(--text-muted);
    border: 0;
    border-radius: var(--radius-sm);
    font: 700 var(--fs-xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .cull-tray-btn:hover {
    color: var(--text-bright);
    background: var(--surface-hover);
  }

  .cull-tray-btn.is-active {
    color: var(--text-bright);
    background: var(--bg-subtle);
  }

  .cull-tray-btn:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .cull-tray-icon {
    flex: none;
    width: var(--fs-sm);
    height: var(--fs-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.7;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-sm) var(--space-md);
  }

  header h2 {
    margin: 0;
    color: var(--text-bright);
    font-size: var(--fs-md);
  }

  header p {
    margin: var(--space-3xs) 0 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
  }

  .close {
    display: grid;
    place-items: center;
    width: 2rem;
    height: 2rem;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .close:hover {
    color: var(--text-bright);
    border-color: var(--primary);
  }

  .tray {
    display: grid;
    min-width: 0;
    margin: var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    corner-shape: squircle;
    overflow: hidden;
  }

  .body {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: var(--space-2xs);
    padding: var(--space-2xs) var(--space-2xs) 0;
    /* Definite row track so the stage (and its object-fit:contain image)
       resolve height:100% against the viewport instead of the image's
       intrinsic height — otherwise tall portraits blow out vertically the
       way wide landscapes did before the min-width:0 fix (voce 17). */
    grid-template-rows: minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
  }

  .inspector {
    display: flex;
    flex-direction: column;
    width: clamp(calc(var(--space-xl) * 10), 30vw, calc(var(--space-xl) * 18));
    min-height: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    corner-shape: squircle;
    background: var(--bg-elevated);
    overflow: hidden;
  }

  .inspector :global(.info-panel) {
    flex: 1;
    min-height: 0;
  }

  .develop-route {
    flex: none;
    padding: var(--space-sm) var(--space-md) var(--space-md);
    border-top: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  .missing-box {
    position: absolute;
    top: 50%;
    left: 50%;
    display: grid;
    gap: var(--space-xs);
    max-width: min(36rem, 80%);
    padding: var(--space-md);
    border: 1px solid var(--error);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    transform: translate(-50%, -50%);
  }
  .missing-box strong {
    color: var(--text-bright);
    font: 600 var(--fs-md) / 1.3 var(--sans);
  }
  .missing-box span {
    color: var(--text-muted);
    font: var(--fs-xs) / 1.4 var(--mono);
    overflow-wrap: anywhere;
  }
  .missing-actions {
    display: flex;
    gap: var(--space-xs);
  }
  .develop-overlay {
    position: absolute;
    right: var(--space-md);
    bottom: var(--space-md);
    width: min(calc(var(--space-xl) * 8), 42%);
    padding: var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }

  .develop-copy {
    display: inline-flex;
    align-items: baseline;
    color: var(--text-bright);
  }

  .develop-key {
    color: var(--primary);
  }

  .close.info-active {
    color: var(--primary);
    border-color: var(--primary);
  }

  .favourite span {
    display: inline-flex;
  }

  .favourite.is-favourite {
    color: var(--primary);
    border-color: var(--primary);
  }

  .favourite.is-favourite :global(svg path) {
    fill: currentColor;
  }

  @keyframes viewer-scrim-in {
    from { opacity: 0; }
    to { opacity: 1; }
  }

  /* Opened tens of times a day: a short fade, no scale. */
  @keyframes viewer-surface-in {
    from { opacity: 0; }
  }
</style>
