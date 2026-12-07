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
  import { manualEdit, manualEditStore } from './lib/store-bridge.js';
  import {
    listLookPacks,
    setActiveLookPack,
    renderLookPackThumbnails,
    jpegBytesToDataUrl,
  } from '../../features/manual-edit/api.js';
  import { showToast } from '../../shared/toast.js';
  import { t } from './lib/i18n.js';
  import { ICONS } from '../../icons.js';
  import GroupHead from './atoms/GroupHead.svelte';
  import StyleSlab from './atoms/StyleSlab.svelte';

  const DEBOUNCE_MS = 500;
  const RETRY_MS = 2000;
  const CACHE_MAX = 96;
  const CLOSED_GROUPS_KEY = 'redlnx.manualEdit.lookCarousel.closedGroups';
  // The films in the groups they are told apart by: a look made after a movie
  // is not the emulation of a film stock. A pack not named here is the
  // photographer's own (imported LUTs, matched looks).
  const PACK_GROUP = { 'camera-looks': 'camera', 'redlnx-looks': 'inspired', t3mujin: 'stocks' };
  const GROUPS = ['own', 'camera', 'inspired', 'stocks'];
  // `revision` changes when the film list does (a LUT import). Mood shows only
  // the kind of film it asks for (`include`), and is told the film on the
  // photo (`onactive`).
  let {
    onselect,
    onpreview,
    onactive,
    selectedKey = null,
    active = true,
    disabled = false,
    revision = 0,
    include = null,
  } = $props();

  let looks = $state([]);
  let thumbs = $state({});
  let observer = null;
  let pendingTimer = null;
  const cache = new Map();
  const visibleKeys = new Set();
  const inflight = new Set();

  const hasPhoto = $derived(!!$manualEditStore.adjustments);
  const activeKey = $derived($manualEditStore.adjustments?.look_pack ?? '');
  const baseKey = $derived.by(() => {
    const s = $manualEditStore;
    if (!s.adjustments) return '';
    // Who wrote each lever never changes a pixel.
    return hashString(
      [
        s.photoPath || '',
        JSON.stringify({ ...s.adjustments, record: undefined }),
        s.lrSeamV1 ? '1' : '0',
      ].join('|'),
    );
  });

  function hashString(text) {
    let hash = 5381;
    for (let i = 0; i < text.length; i++) hash = ((hash << 5) + hash + text.charCodeAt(i)) >>> 0;
    return hash.toString(36);
  }

  const shownLooks = $derived(include ? looks.filter((look) => include(look.key)) : looks);
  const allKeys = $derived(['', ...shownLooks.map((l) => l.key)]);
  const groups = $derived(
    GROUPS.map((id) => ({ id, looks: shownLooks.filter((look) => (PACK_GROUP[look.pack] ?? 'own') === id) }))
      .filter((group) => group.looks.length),
  );

  let closedGroups = $state(readClosedGroups());

  function readClosedGroups() {
    try {
      const stored = JSON.parse(localStorage.getItem(CLOSED_GROUPS_KEY) || '[]');
      return Array.isArray(stored) ? stored : [];
    } catch (_) {
      return [];
    }
  }

  function toggleGroup(id) {
    closedGroups = closedGroups.includes(id) ? closedGroups.filter((key) => key !== id) : [...closedGroups, id];
    try {
      localStorage.setItem(CLOSED_GROUPS_KEY, JSON.stringify(closedGroups));
    } catch (_) {
      return;
    }
  }

  function labelFor(key) {
    if (!key) return t('manualEdit.lookCarousel.none');
    return looks.find((l) => l.key === key)?.label || key;
  }

  function cacheKey(base, look) {
    return `${base}|${look}`;
  }

  function syncThumbs() {
    const next = {};
    for (const key of allKeys) {
      const url = cache.get(cacheKey(baseKey, key));
      if (url) next[key] = url;
    }
    thumbs = next;
  }

  function requestVisible() {
    if (!active || !hasPhoto || !baseKey || inflight.size) return;
    const requestBase = baseKey;
    const wanted = [...new Set([...(selectedKey !== null ? [selectedKey] : []), ...visibleKeys])];
    const missing = wanted.filter((key) => {
      const ck = cacheKey(requestBase, key);
      return !cache.has(ck) && !inflight.has(ck);
    }).slice(0, 6);
    if (!missing.length) return;
    let succeeded = false;
    missing.forEach((key) => inflight.add(cacheKey(requestBase, key)));
    const s = manualEdit.getState();
    renderLookPackThumbnails(missing, s.adjustments, s.lrSeamV1)
      .then((result) => {
        succeeded = true;
        for (const item of result.thumbs) {
          cache.set(
            cacheKey(requestBase, item.key),
            jpegBytesToDataUrl(Uint8Array.from(item.jpeg)),
          );
          while (cache.size > CACHE_MAX) cache.delete(cache.keys().next().value);
        }
        if (requestBase === baseKey) syncThumbs();
      })
      .catch((err) => {
        console.warn('[manual-edit:look-carousel] thumb render failed', err);
        clearTimeout(pendingTimer);
        pendingTimer = setTimeout(requestVisible, RETRY_MS);
      })
      .finally(() => {
        missing.forEach((key) => inflight.delete(cacheKey(requestBase, key)));
        if (succeeded || requestBase !== baseKey) requestVisible();
      });
  }

  function observe(node, key) {
    node.dataset.look = key;
    observer?.observe(node);
    return {
      destroy() {
        observer?.unobserve(node);
        visibleKeys.delete(key);
      },
    };
  }

  $effect(() => {
    void active;
    void selectedKey;
    void baseKey;
    void allKeys;
    if (!hasPhoto) {
      thumbs = {};
      return;
    }
    syncThumbs();
    clearTimeout(pendingTimer);
    pendingTimer = setTimeout(requestVisible, DEBOUNCE_MS);
    return () => clearTimeout(pendingTimer);
  });

  $effect(() => {
    if (selectedKey !== null) onpreview?.({ key: selectedKey, src: thumbs[selectedKey] || '' });
  });

  $effect(() => onactive?.({ key: activeKey, name: activeKey ? labelFor(activeKey) : '' }));

  async function pick(key) {
    const photoPath = $manualEditStore.photoPath;
    if (onselect) {
      onselect({ key, name: labelFor(key), src: thumbs[key] || '' });
      return;
    }
    try {
      await setActiveLookPack(null);
      if ($manualEditStore.photoPath !== photoPath) return;
      manualEdit.setActiveLookPack(null);
      manualEdit.setAdjustmentsPath('look_pack', key || null);
    } catch (err) {
      showToast(String(err), 'error');
    }
  }

  onMount(() => {
    observer = new IntersectionObserver(
      (entries) => {
        let added = false;
        for (const entry of entries) {
          const key = entry.target.dataset.look ?? '';
          if (entry.isIntersecting) {
            if (!visibleKeys.has(key)) {
              visibleKeys.add(key);
              added = true;
            }
          } else {
            visibleKeys.delete(key);
          }
        }
        if (added) requestVisible();
      },
      { threshold: 0.1 },
    );
    return () => { observer.disconnect(); clearTimeout(pendingTimer); };
  });

  $effect(() => {
    void revision;
    listLookPacks()
      .then((list) => {
        looks = list;
      })
      .catch((err) => console.error('[manual-edit:look-carousel] failed to list packs', err));
  });
</script>

{#snippet cell(key)}
  <div class="look-cell" use:observe={key}>
    <StyleSlab
      shape="wide"
      name={labelFor(key)}
      cover={thumbs[key] ?? null}
      pending={selectedKey === key && !thumbs[key]}
      selected={selectedKey === key}
      {disabled}
      active={activeKey === key}
      onselect={() => pick(key)}
    />
  </div>
{/snippet}

<div class="look-carousel">
{#if shownLooks.length}
  <GroupHead label={t('manualEdit.lookCarousel.title')} count={shownLooks.length} />
{/if}

{#if hasPhoto && shownLooks.length}
  <div class="look-grid" role="listbox" aria-label={t('manualEdit.lookCarousel.title')}>
    {@render cell('')}
  </div>
  {#each groups as group (group.id)}
    {@const open = !closedGroups.includes(group.id)}
    {@const label = t(`manualEdit.lookCarousel.groups.${group.id}`)}
    <button type="button" class="look-group" aria-expanded={open} onclick={() => toggleGroup(group.id)}>
      <span class="look-group-mark" aria-hidden="true">{@html ICONS[open ? 'chevronDown' : 'chevronRight'](12)}</span>
      <span class="look-group-name">{label}</span>
      <small>{group.looks.length}</small>
    </button>
    {#if open}
      <div class="look-grid" role="listbox" aria-label={label}>
        {#each group.looks as look (look.key)}
          {@render cell(look.key)}
        {/each}
      </div>
    {/if}
  {/each}
{:else if hasPhoto}
  <span class="look-carousel-empty">{t('manualEdit.lookCarousel.empty')}</span>
{:else}
  <span class="look-carousel-empty">{t('manualEdit.lookCarousel.noPhoto')}</span>
{/if}
</div>

<style>
  .look-carousel {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    min-width: 0;
  }

  .look-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(8rem, 1fr));
    gap: var(--space-2xs);
    min-width: 0;
  }

  .look-cell {
    display: grid;
    min-width: 0;
    width: 100%;
  }
  .look-cell :global(.slab) { width: 100%; }

  .look-group {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
    padding: var(--space-2xs) 0;
    border: 0;
    border-top: 1px solid var(--border);
    border-radius: 0;
    background: transparent;
    color: var(--text);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
    cursor: pointer;
  }
  .look-group:hover,
  .look-group:focus-visible {
    color: var(--text-bright);
  }
  .look-group:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .look-group-mark {
    display: flex;
    flex: none;
    color: var(--text-muted);
  }
  .look-group-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-align: left;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .look-group small {
    color: var(--text-muted);
    font-size: inherit;
  }

  .look-carousel-empty {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }
</style>
