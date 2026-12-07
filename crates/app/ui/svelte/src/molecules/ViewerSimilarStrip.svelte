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
  const RESULT_CACHE_LIMIT = 128;
  const RESULT_CACHE_TTL_MS = 60_000;
  const resultCache = new Map();
  const requestCache = new Map();
  const cacheKey = (id, mode) => `${id}|${mode}`;
</script>

<script>
  import {
    t,
    similarPhotos,
    libraryThumbnail,
    libraryThumbnailUrl,
  } from '../lib/library-bridge.js';
  import Button from '../atoms/Button.svelte';
  import Spinner from '../atoms/Spinner.svelte';

  // `elsewhere` excludes the photo's own collections: without any it would
  // repeat the plain search, so the option only shows for collected photos.
  let { assetId = null, inCollection = false, onselect } = $props();

  const SIMILAR_K = 12;
  const pendingThumbs = new Set();
  const failedThumbs = new Set();

  let cards = $state([]);
  let thumbRevision = $state(0);
  let indexed = $state(null);
  let loading = $state(false);
  let error = $state('');
  let mode = $state('similar');
  let token = 0;
  const searched = $derived(indexed !== null);

  function loadThumbs(list, run) {
    for (const card of list) {
      const id = card.asset_id;
      if (libraryThumbnailUrl(id) || pendingThumbs.has(id) || failedThumbs.has(id)) continue;
      pendingThumbs.add(id);
      libraryThumbnail(id, 'visible')
        .then(() => {
          if (run === token) thumbRevision += 1;
        })
        .catch(() => failedThumbs.add(id))
        .finally(() => pendingThumbs.delete(id));
    }
  }

  function thumbOf(card) {
    void thumbRevision;
    return libraryThumbnailUrl(card.asset_id);
  }

  function applyResult(result, run) {
    if (run !== token) return;
    indexed = result.indexed === true;
    cards = Array.isArray(result.photos) ? result.photos : [];
    loadThumbs(cards, run);
  }

  function requestSimilar(id, requestedMode) {
    const key = cacheKey(id, requestedMode);
    if (requestCache.has(key)) return requestCache.get(key);
    const request = similarPhotos(id, SIMILAR_K, requestedMode)
      .then((result) => {
        const normalized = {
          indexed: result?.indexed === true,
          photos: Array.isArray(result?.photos) ? result.photos : [],
        };
        if (normalized.indexed) {
          if (resultCache.size >= RESULT_CACHE_LIMIT) {
            resultCache.delete(resultCache.keys().next().value);
          }
          resultCache.set(key, {
            result: normalized,
            expiresAt: Date.now() + RESULT_CACHE_TTL_MS,
          });
        }
        return normalized;
      })
      .finally(() => requestCache.delete(key));
    requestCache.set(key, request);
    return request;
  }

  function startSearch(requestedMode) {
    const id = assetId;
    if (!id || loading) return;
    const run = ++token;
    mode = requestedMode;
    cards = [];
    indexed = null;
    error = '';
    loading = true;
    requestSimilar(id, requestedMode)
      .then((result) => applyResult(result, run))
      .catch((reason) => {
        if (run === token) error = t('catalog.viewerSimilarError', { error: String(reason) });
      })
      .finally(() => {
        if (run === token) loading = false;
      });
  }

  $effect(() => {
    const id = assetId;
    const run = ++token;
    mode = 'similar';
    cards = [];
    indexed = null;
    loading = false;
    error = '';
    if (!id) return;
    const cached = resultCache.get(cacheKey(id, 'similar'));
    if (cached?.expiresAt > Date.now()) {
      applyResult(cached.result, run);
      return;
    }
    resultCache.delete(cacheKey(id, 'similar'));
  });
</script>

{#if assetId}
  <section class="similar">
    <h3>{t('catalog.viewerInfoSimilar')}</h3>
    {#if loading}
      <p class="similar-state loading" aria-live="polite">
        <Spinner size="1rem" label={t('catalog.viewerSimilarLoading')} />
        <span>{t('catalog.viewerSimilarLoading')}</span>
      </p>
    {:else if error}
      <p class="similar-state error" role="alert">{error}</p>
    {:else if indexed === false}
      <p class="similar-state">{t('catalog.viewerSimilarNotIndexed')}</p>
    {:else if indexed && cards.length === 0}
      <p class="similar-state">
        {mode === 'elsewhere'
          ? t('catalog.viewerSimilarElsewhereEmpty')
          : t('catalog.viewerSimilarEmpty')}
      </p>
    {:else if cards.length}
      <div class="similar-grid">
        {#each cards as card (card.variant_id || card.asset_id)}
          <button
            type="button"
            class="similar-thumb"
            aria-label={card.path}
            onclick={() => onselect?.(card)}
          >
            {#if thumbOf(card)}
              <img src={thumbOf(card)} alt="" loading="lazy" draggable="false" />
            {/if}
          </button>
        {/each}
      </div>
    {/if}
    <div class="similar-actions">
      <Button size="sm" selected={searched && mode === 'similar'} onclick={() => startSearch('similar')}>
        {t('catalog.viewerSimilarStart')}
      </Button>
      {#if inCollection}
        <Button
          size="sm"
          variant="ghost"
          selected={searched && mode === 'elsewhere'}
          onclick={() => startSearch('elsewhere')}
        >
          {t('catalog.viewerSimilarElsewhere')}
        </Button>
      {/if}
    </div>
  </section>
{/if}

<style>
  .similar {
    display: flex;
    flex-direction: column;
    gap: var(--space-xs);
  }

  h3 {
    margin: 0 0 var(--space-3xs);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .similar-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2xs);
  }

  .similar-state {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .similar-state.loading {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
  }

  .similar-state.error {
    color: var(--error);
  }

  .similar-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2xs);
  }

  .similar-thumb {
    aspect-ratio: 3 / 2;
    padding: 0;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--media-bg);
    cursor: pointer;
  }

  .similar-thumb:hover {
    border-color: var(--primary);
  }

  .similar-thumb:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .similar-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
</style>
