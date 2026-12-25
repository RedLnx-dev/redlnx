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
  import { formatShutter } from '../manual-edit-photo-info.js';
  import { basename } from '../../shared/path.js';
  import { tick } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import Input from '../atoms/Input.svelte';
  import ViewerSimilarStrip from './ViewerSimilarStrip.svelte';
  import FaceImage from '../atoms/FaceImage.svelte';
  import { photoFaces } from '../lib/library/people.svelte.js';
  import PhotoMap from './PhotoMap.svelte';
  import { coreStore } from '../lib/store-bridge.js';
  import { formatBytes } from '../lib/format-bytes.js';
  import { libraryRenamePhoto, showToast, t } from '../lib/library-bridge.js';
  import { revealInFileManager } from '../lib/reveal-action.js';
  import { loadKeywords, updateKeywords } from '../lib/keyword-bridge.js';
  import { IPTC_FIELDS, loadIptc, openIptcEditor, rememberIptcValues, writeIptcChanges } from '../lib/iptc.svelte.js';

  let { details = null, error = '', onsimilar, oncollection, onfacet, onmap, onperson, onrenamed } = $props();

  // The people the faces index found in the photo.
  let faces = $state([]);
  $effect(() => {
    const assetId = details?.asset_id;
    faces = [];
    if (!assetId) return;
    let live = true;
    photoFaces(assetId)
      .then((list) => live && (faces = list.filter((face) => face.person && !face.person.hidden)))
      .catch(() => {});
    return () => (live = false);
  });

  // The IPTC fields of the photo on show, read again when they are edited.
  const editable = ['title', 'caption', 'creator', 'copyright', 'sublocation', 'city', 'country'];
  let iptc = $state.raw(null);
  let iptcError = $state('');
  let editing = $state('');
  let text = $state('');
  let writing = $state(0);
  let iptcRevision = $state(0);
  const iptcRows = $derived(
    IPTC_FIELDS.filter((key) => key !== 'copyrightStatus' && !editable.includes(key) && iptc?.[key]).map((key) => ({
      label: t(`iptc.fields.${key}`),
      value: iptc[key],
    })),
  );
  let shownPath = '';
  $effect(() => {
    void iptcRevision;
    const path = details?.path;
    // Read again after a write, the field being typed in stays.
    if (path !== shownPath) {
      shownPath = path;
      iptc = null;
      iptcError = editing = '';
    }
    if (!path) return;
    let live = true;
    loadIptc([path])
      .then(([fields]) => live && (iptc = fields))
      .catch((failure) => { if (live) iptcError = String(failure); });
    return () => (live = false);
  });
  $effect(() => {
    const updated = ({ detail }) => {
      if (detail.paths.includes(details?.path)) iptcRevision += 1;
    };
    window.addEventListener('redlnx:iptc-updated', updated);
    return () => window.removeEventListener('redlnx:iptc-updated', updated);
  });

  function editKey(event) {
    if (event.isComposing || event.shiftKey || !['Escape', 'Enter'].includes(event.key)) return;
    event.stopPropagation();
    event.preventDefault();
    if (event.repeat) return;
    if (event.key === 'Escape') editing = '';
    else saveField();
  }

  // One write at a time, in the order the fields were left.
  let writes = Promise.resolve();

  /// Writes the field being left; only Escape leaves it as it was.
  function saveField() {
    const key = editing;
    const path = details?.path;
    const value = text.trim();
    editing = '';
    if (!key || !iptc || value === (iptc[key] ?? '')) return;
    const before = iptc[key];
    const change = { [key]: value };
    iptc = { ...iptc, ...change };
    iptcError = '';
    writing += 1;
    writes = writes.then(async () => {
      const failed = await writeIptcChanges([{ path, change }]);
      writing -= 1;
      if (!failed.has(path)) {
        rememberIptcValues(change);
        return;
      }
      if (details?.path !== path) {
        showToast(`${basename(path)}: ${failed.get(path)}`, 'error');
        return;
      }
      iptc = { ...iptc, [key]: before };
      iptcError = failed.get(path);
      if (!editing) [editing, text] = [key, value];
    });
  }

  let keywordSnapshot = $state(null);
  let keywordDraft = $state('');
  let keywordBusy = $state(false);
  let keywordError = $state('');
  let keywordConflict = $state(false);
  let keywordGeneration = 0;
  const keywordPaths = $derived(keywordSnapshot?.paths ?? details?.keywords.map((name) => [name]) ?? []);

  $effect(() => {
    const assetId = details?.asset_id;
    const generation = ++keywordGeneration;
    keywordSnapshot = null;
    keywordDraft = '';
    keywordError = '';
    keywordConflict = false;
    keywordBusy = Boolean(assetId);
    if (assetId) reloadKeywords(assetId, generation);
    return () => { keywordGeneration++; };
  });

  async function reloadKeywords(assetId = details?.asset_id, generation = keywordGeneration) {
    if (!assetId) return;
    keywordBusy = true;
    try {
      const snapshot = await loadKeywords(assetId);
      if (generation !== keywordGeneration) return;
      keywordSnapshot = snapshot;
      keywordConflict = false;
      keywordError = snapshot.indexError ?? '';
    } catch (failure) {
      if (generation === keywordGeneration) keywordError = String(failure);
    } finally {
      if (generation === keywordGeneration) keywordBusy = false;
    }
  }

  async function saveKeywords(paths) {
    if (!keywordSnapshot || keywordBusy || keywordConflict) return;
    const generation = keywordGeneration;
    keywordBusy = true;
    keywordError = '';
    try {
      const result = await updateKeywords({
        assetId: details.asset_id,
        revision: keywordSnapshot.revision,
        sidecarPath: keywordSnapshot.sidecarPath,
        paths,
      });
      if (generation !== keywordGeneration) return;
      keywordSnapshot = result.snapshot;
      keywordConflict = result.status === 'stale';
      keywordError = result.snapshot.indexError ?? result.error ?? '';
      if (!keywordConflict) keywordDraft = '';
    } catch (failure) {
      if (generation === keywordGeneration) keywordError = String(failure);
    } finally {
      if (generation === keywordGeneration) keywordBusy = false;
    }
  }

  async function addKeyword(event) {
    event.preventDefault();
    if (!keywordDraft.trim()) return;
    await saveKeywords([...keywordPaths, keywordDraft.split('|')]);
    // Saving disables the field, which drops its focus: hand it back.
    await tick();
    if (keywordAdding) keywordForm?.querySelector('input')?.focus();
  }

  // The field opens on demand and stays open after Enter, so several keywords
  // go in one after the other; Esc or leaving it empty closes it.
  let keywordAdding = $state(false);
  let keywordForm = $state(null);

  $effect(() => {
    void details?.asset_id;
    keywordAdding = false;
  });

  async function openKeywordAdd() {
    keywordAdding = true;
    await tick();
    keywordForm?.querySelector('input')?.focus();
  }

  function keywordFormKey(event) {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    keywordDraft = '';
    keywordAdding = false;
  }

  function closeKeywordAddIfEmpty() {
    if (!keywordDraft.trim()) keywordAdding = false;
  }

  const COLOR_NAMES = { 1: 'red', 2: 'yellow', 3: 'green', 4: 'blue', 5: 'purple', 6: 'custom' };
  const COLOR_TOKENS = {
    1: 'var(--error)',
    2: 'var(--accent-yellow)',
    3: 'var(--success)',
    4: 'var(--accent-blue)',
    5: 'var(--accent-purple)',
  };
  const FOCAL_TOLERANCE_MM = 0.5;
  const ISO_BAND_BASE = 100;
  const APERTURE_TOLERANCE = 0.05;

  const fileName = $derived.by(() => {
    if (!details) return '';
    const base = basename(details.path);
    const copy =
      details.variant_kind && details.variant_kind !== 'master' ? details.variant_label : '';
    return copy ? `${base}, ${copy}` : base;
  });

  // Double-click renames the file on disk. Only the stem is edited: the
  // extension names the format and stays. A virtual copy has no file of its own.
  const renamable = $derived(
    Boolean(details?.path && details.asset_id) && (!details.variant_kind || details.variant_kind === 'master'),
  );
  let renaming = $state(false);
  let renameBusy = $state(false);
  let nameDraft = $state('');

  $effect(() => {
    void details?.path;
    renaming = false;
  });

  function splitName(name) {
    const dot = name.lastIndexOf('.');
    return dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ''];
  }

  const nameStem = $derived(splitName(fileName)[0]);
  const nameExt = $derived(splitName(fileName)[1]);

  function startRename() {
    if (!renamable || renameBusy) return;
    nameDraft = nameStem;
    renaming = true;
  }

  async function commitRename() {
    if (!renaming) return;
    renaming = false;
    const stem = nameDraft.trim();
    if (!stem || stem === nameStem || /[\\/]/.test(stem)) return;
    // The viewer can step to another photo before the rename returns.
    const assetId = details.asset_id;
    const name = `${stem}${nameExt}`;
    renameBusy = true;
    try {
      await libraryRenamePhoto(assetId, name);
      onrenamed?.(assetId, name);
    } catch (failure) {
      showToast(String(failure), 'error');
    } finally {
      renameBusy = false;
    }
  }

  function renameKey(event) {
    if (event.key === 'Enter') {
      event.preventDefault();
      void commitRename();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      renaming = false;
    }
  }

  function focusSelect(node) {
    node.focus();
    node.select();
  }

  function formatDate(ts) {
    return String(ts).slice(0, 16).replace('T', ' ');
  }

  function camera(d) {
    return [d.make, d.model].filter(Boolean).join(' ');
  }

  function dayFacet(ts) {
    const start = new Date(ts);
    if (Number.isNaN(start.getTime())) return null;
    start.setHours(0, 0, 0, 0);
    const end = new Date(start);
    end.setDate(end.getDate() + 1);
    return { capture_from: start.toISOString(), capture_to: end.toISOString() };
  }

  function isoFacet(iso) {
    if (!(iso > 0)) return null;
    const stops = Math.floor(Math.log2(Math.max(iso, ISO_BAND_BASE) / ISO_BAND_BASE));
    const min = Math.round(ISO_BAND_BASE * 2 ** stops);
    return { iso_min: min, iso_max: min * 2 };
  }

  function fileRows(d) {
    // Every rendered format is filed as `jpeg`: its extension names it.
    const kind = d.kind === 'jpeg' ? String(d.path ?? '').split('.').pop() : d.kind;
    const rows = [{ label: t('catalog.infoKind'), value: String(kind).toUpperCase() }];
    if (d.width && d.height) {
      rows.push({ label: t('catalog.infoDimensions'), value: `${d.width} × ${d.height}` });
    }
    if (d.bytes) rows.push({ label: t('catalog.infoSize'), value: formatBytes(d.bytes) });
    return rows;
  }

  function shotRows(d) {
    const rows = [];
    if (d.capture_ts) {
      rows.push({
        label: t('catalog.infoDate'),
        value: formatDate(d.capture_ts),
        facet: dayFacet(d.capture_ts),
      });
    }
    const body = camera(d);
    if (body) {
      rows.push({
        label: t('catalog.infoCamera'),
        value: body,
        facet: { make: d.make ?? null, model: d.model ?? null },
      });
    }
    if (d.lens) rows.push({ label: t('catalog.infoLens'), value: d.lens, facet: { lens: d.lens } });
    if (d.focal_length) {
      rows.push({
        label: t('catalog.infoFocal'),
        value: `${d.focal_length} mm`,
        facet: {
          focal_min: d.focal_length - FOCAL_TOLERANCE_MM,
          focal_max: d.focal_length + FOCAL_TOLERANCE_MM,
        },
      });
    }
    if (d.iso) {
      rows.push({ label: t('catalog.infoIso'), value: String(d.iso), facet: isoFacet(d.iso) });
    }
    const shutter = d.shutter_speed ? formatShutter(d.shutter_speed, null) : null;
    if (shutter) rows.push({ label: t('catalog.infoShutter'), value: shutter });
    if (d.aperture) {
      rows.push({
        label: t('catalog.infoAperture'),
        value: `f/${d.aperture.toFixed(1)}`,
        facet: {
          aperture_min: d.aperture - APERTURE_TOLERANCE,
          aperture_max: d.aperture + APERTURE_TOLERANCE,
        },
      });
    }
    return rows;
  }

  function facetHint(row) {
    return t('catalog.infoFilterBy', { label: row.label, value: row.value });
  }

  async function copyPath() {
    try {
      await navigator.clipboard.writeText(details.path);
      showToast(t('catalog.infoPathCopied'), 'success');
    } catch (_) {
      showToast(t('catalog.infoPathCopyFailed'), 'error');
    }
  }

  function openInFileManager() {
    revealInFileManager(details.path);
  }

  const hasClassification = $derived(
    details && (details.rating > 0 || details.pick || details.reject || details.color_label > 0),
  );
</script>

{#snippet valueRow(row)}
  <div class="info-row">
    <span class="info-label">{row.label}</span>
    {#if row.facet}
      <button
        type="button"
        class="info-value info-link"
        aria-label={facetHint(row)}
        onclick={() => onfacet?.({ facets: row.facet, label: `${row.label} ${row.value}` })}
      >
        {row.value}
      </button>
    {:else}
      <span class="info-value">{row.value}</span>
    {/if}
  </div>
{/snippet}

<aside class="info-panel">
  {#if error}
    <p class="info-error">{error}</p>
  {:else if details}
    <section class="info-section info-file">
      <h3>{t('catalog.viewerInfoFile')}</h3>
      {#if hasClassification}
        <div class="info-status">
          {#if details.rating > 0}
            <span class="info-flag">
              <svg viewBox="0 0 16 16" width="10" height="10" aria-hidden="true">
                <path
                  d="M8 1l2.1 4.4 4.9.7-3.5 3.4.8 4.8L8 12l-4.3 2.3.8-4.8L1 6.1l4.9-.7z"
                  fill="currentColor"
                />
              </svg>
              {details.rating}
            </span>
          {/if}
          {#if details.pick}
            <span class="info-flag active">{t('catalog.quickPick')}</span>
          {/if}
          {#if details.reject}
            <span class="info-flag">{t('catalog.quickReject')}</span>
          {/if}
          {#if details.color_label > 0}
            <span class="info-flag">
              {#if COLOR_TOKENS[details.color_label]}
                <span class="info-swatch" style:background={COLOR_TOKENS[details.color_label]}
                ></span>
              {/if}
              {COLOR_NAMES[details.color_label] ?? details.color_label}
            </span>
          {/if}
        </div>
      {/if}
      {#if renaming}
        <p class="info-filename">
          <input
            class="info-rename"
            aria-label={t('catalog.collectionsRename')}
            spellcheck="false"
            autocomplete="off"
            bind:value={nameDraft}
            use:focusSelect
            onkeydown={renameKey}
            onblur={commitRename}
          />{nameExt}
        </p>
      {:else}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <p class="info-filename" class:renamable class:busy={renameBusy} ondblclick={startRename}>{fileName}</p>
      {/if}

      <div class="info-row info-path-row">
        <button
          type="button"
          class="info-value info-path"
          aria-label={t('catalog.infoPathCopy')}
          onclick={copyPath}
        >
          {details.path}
        </button>
        <button
          type="button"
          class="info-reveal"
          aria-label={t('catalog.infoPathReveal')}
          onclick={openInFileManager}
        >
          <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
            <path
              d="M2 4.5a1 1 0 011-1h3l1.4 1.6H13a1 1 0 011 1V12a1 1 0 01-1 1H3a1 1 0 01-1-1z"
              fill="none"
              stroke="currentColor"
              stroke-width="1.3"
            />
            <path
              d="M6.6 8.6h3.8M9 7.2l1.6 1.4L9 10"
              fill="none"
              stroke="currentColor"
              stroke-width="1.3"
            />
          </svg>
        </button>
      </div>

      {#each fileRows(details) as row (row.label)}
        {@render valueRow(row)}
      {/each}
    </section>

    {#if shotRows(details).length}
      <section class="info-section">
        <h3>{t('catalog.viewerInfoShot')}</h3>
        {#each shotRows(details) as row (row.label)}
          {@render valueRow(row)}
        {/each}
      </section>
    {/if}

    {#if details.latitude != null && details.longitude != null}
      <section class="info-section">
        <h3>{t('catalog.viewerInfoLocation')}</h3>
        <div class="info-map">
          <PhotoMap
            compact
            points={[{ longitude: details.longitude, latitude: details.latitude }]}
            initialBounds={[details.longitude, details.latitude, details.longitude, details.latitude]}
            allowOnlineMaps={$coreStore.settings.allowOnlineMaps === true}
          />
        </div>
        <div class="info-row">
          <span class="info-value">{details.latitude.toFixed(5)}, {details.longitude.toFixed(5)}</span>
          {#if onmap}<Button variant="ghost" size="sm" onclick={() => onmap(details)}>{t('catalog.mapShowOnMap')}</Button>{/if}
        </div>
      </section>
    {/if}

    {#if details.collections.length}
      <section class="info-section">
        <h3>{t('catalog.viewerInfoCollections')}</h3>
        <div class="info-collections">
          {#each details.collections as name, index (details.collection_ids?.[index] ?? `${name}-${index}`)}
            {@const collectionId = details.collection_ids?.[index]}
            {#if collectionId}
              <button
                type="button"
                class="info-collection"
                onclick={() => oncollection?.({ id: collectionId, name })}
              >
                {name}
              </button>
            {:else}
              <span>{name}</span>
            {/if}
          {/each}
        </div>
      </section>
    {/if}

    {#if faces.length}
      <section class="info-section">
        <h3>{t('people.title')}</h3>
        <div class="info-people">
          {#each faces as face (face.detection_id)}
            <button
              type="button"
              class="info-person"
              aria-label={face.person.name || t('people.person')}
              onclick={() => onperson?.({ id: face.person.person_id, assetId: details.asset_id })}
            >
              <span class="info-person-face"><FaceImage detectionId={face.detection_id} /></span>
              {#if face.person.name}<span class="info-person-name">{face.person.name}</span>{/if}
            </button>
          {/each}
        </div>
      </section>
    {/if}

      <section class="info-section">
        <div class="info-section-head">
          <h3>{t('catalog.viewerInfoKeywords')}</h3>
          {#if !keywordAdding}
            <Button variant="ghost" size="sm" aria-label={t('catalog.keywordAdd')}
              disabled={!keywordSnapshot || keywordBusy || keywordConflict} onclick={openKeywordAdd}>
              <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
                <path d="M8 3v10M3 8h10" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
              </svg>
            </Button>
          {/if}
        </div>
        <div class="info-chips">
          {#each keywordPaths as path (JSON.stringify(path))}
            {@const keyword = path.at(-1)}
            <span class="info-tag">
              <button
                type="button"
                class="info-keyword"
                aria-label={t('catalog.infoFilterBy', {
                  label: t('catalog.viewerInfoKeywords'),
                  value: keyword,
                })}
                onclick={() => onfacet?.({ facets: { keyword }, label: keyword })}
              >
                {path.join(' | ')}
              </button>
              <CloseButton
                label={t('catalog.keywordRemove')}
                disabled={!keywordSnapshot || keywordBusy || keywordConflict}
                onclick={() => saveKeywords(keywordPaths.filter((item) => item !== path))}
              />
            </span>
          {/each}
        </div>
        {#if keywordAdding}
          <form class="info-keyword-form" bind:this={keywordForm} onsubmit={addKeyword}>
            <Input bind:value={keywordDraft} aria-label={t('catalog.keywordAdd')} placeholder={t('catalog.keywordAdd')}
              disabled={!keywordSnapshot || keywordBusy || keywordConflict}
              onkeydown={keywordFormKey} onblur={closeKeywordAddIfEmpty} />
          </form>
        {/if}
        {#if keywordConflict}
          <p class="info-error">{t('catalog.keywordConflict')}</p>
        {/if}
        {#if keywordError}
          <p class="info-error">{t('catalog.keywordEditFailed')}: {keywordError}</p>
        {/if}
        {#if keywordConflict || keywordError}
          <Button size="sm" disabled={keywordBusy} onclick={() => reloadKeywords()}>{t('catalog.keywordReload')}</Button>
        {/if}
      </section>

    <section class="info-section">
      <div class="info-section-head">
        <h3>{t('iptc.title')}</h3>
        <Button size="sm" disabled={writing > 0} onclick={() => openIptcEditor([details])}>
          {t('iptc.edit')}
        </Button>
      </div>
      {#if iptcError}<p class="info-error" role="alert">{iptcError}</p>{/if}
      {#each editable as key (key)}
        {@const label = t(`iptc.fields.${key}`)}
        <div class="info-row">
          <span class="info-label">{label}</span>
          {#if editing === key}
            {#if key === 'caption'}
              <textarea class="form-input" rows="4" aria-label={label} bind:value={text} use:focusSelect
                onkeydown={editKey} onblur={saveField}></textarea>
            {:else}
              <input class="form-input" aria-label={label} bind:value={text} use:focusSelect
                onkeydown={editKey} onblur={saveField} />
            {/if}
          {:else}
            <button type="button" class="info-value info-link" disabled={!iptc}
              aria-label={`${label} ${iptc?.[key] ?? ''}`}
              onclick={() => { text = iptc[key] ?? ''; editing = key; iptcError = ''; }}>
              {iptc?.[key] || '—'}
            </button>
          {/if}
        </div>
      {/each}
      {#each iptcRows as row (row.label)}
        {@render valueRow(row)}
      {/each}
    </section>

    <ViewerSimilarStrip
      assetId={details.asset_id}
      inCollection={details.collections.length > 0}
      onselect={onsimilar}
    />
  {/if}
</aside>

<style>
  .info-panel {
    --info-row-gutter: calc(var(--space-2xs) * -1);

    display: flex;
    flex-direction: column;
    gap: var(--space-lg);
    overflow-y: auto;
    padding: var(--space-md) var(--space-lg);
    background: var(--bg-elevated);
  }

  .info-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
  }

  .info-file {
    position: relative;
  }

  .info-section + .info-section,
  .info-section + :global(.similar) {
    padding-top: var(--space-md);
    border-top: 1px solid var(--border);
  }

  h3 {
    margin: 0 0 var(--space-2xs);
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .info-filename {
    display: flex;
    align-items: baseline;
    margin: 0;
    color: var(--text-bright);
    font: 700 var(--fs-lg) / 1.2 var(--mono);
    overflow-wrap: anywhere;
  }

  .info-filename.renamable {
    cursor: text;
  }

  .info-filename.busy {
    opacity: 0.6;
  }

  .info-rename {
    flex: 1;
    min-width: 0;
    padding: 0;
    border: 0;
    border-bottom: 1px solid var(--primary);
    background: transparent;
    color: inherit;
    font: inherit;
    outline: none;
  }

  .info-row {
    display: grid;
    grid-template-columns: minmax(calc(var(--space-xl) * 3), auto) minmax(0, 1fr);
    align-items: baseline;
    gap: var(--space-sm);
    min-width: 0;
    margin-inline: var(--info-row-gutter);
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    transition: background var(--dur-fast) var(--ease-hover);
  }

  .info-row .form-input {
    min-width: 0;
    width: 100%;
    padding: var(--space-2xs);
    font: 500 var(--fs-xs) / 1.4 var(--mono);
  }

  .info-row:hover {
    background: var(--bg-subtle);
  }

  /* The path sits under the file name with no label, across the whole width. */
  .info-path-row {
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: start;
    margin-bottom: var(--space-xs);
  }

  .info-label {
    flex: none;
    color: var(--text-muted);
    font: 400 var(--fs-xs) / 1.35 var(--mono);
    transition: color var(--dur-fast) var(--ease-hover);
  }

  .info-row:hover .info-label {
    color: var(--text);
  }

  .info-value {
    min-width: 0;
    color: var(--text-bright);
    font: 600 var(--fs-xs) / 1.35 var(--mono);
    text-align: end;
    overflow-wrap: anywhere;
  }

  /* Values read as they are stored: a path or a lens name in capitals is not
     the same string, so the global button casing stays off them. */
  button.info-value {
    padding: 0;
    border: 0;
    background: transparent;
    letter-spacing: normal;
    text-transform: none;
    cursor: pointer;
  }

  .info-link:hover,
  .info-link:focus-visible {
    color: var(--primary);
    text-decoration: underline;
    text-underline-offset: var(--space-3xs);
  }

  .info-path {
    color: var(--text-muted);
    font-weight: 400;
    text-align: left;
  }

  .info-path:hover,
  .info-path:focus-visible {
    color: var(--primary);
  }

  .info-reveal {
    display: inline-grid;
    flex: none;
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

  .info-reveal:hover,
  .info-reveal:focus-visible {
    border-color: var(--primary-border);
    color: var(--primary);
  }

  .info-status {
    position: absolute;
    top: 0;
    right: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2xs);
    max-width: 60%;
  }

  .info-flag {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: capitalize;
  }

  .info-flag.active {
    border-color: var(--primary-border);
    color: var(--primary);
  }

  .info-swatch {
    display: block;
    width: 0.7rem;
    height: 0.7rem;
    border-radius: var(--radius-pill);
  }

  .info-chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3xs);
  }

  /* A keyword filters the library: a filled tag, no frame, the accent on hover. */
  .info-tag {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    background: var(--surface-hover);
    border-radius: var(--radius-sm);
    color: var(--text);
    font: var(--fs-2xs) / 1 var(--mono);
    transition: background-color var(--dur-fast) var(--ease-hover);
  }

  .info-tag:hover,
  .info-tag:focus-within {
    background: var(--primary-bg);
    color: var(--text-bright);
  }

  .info-keyword {
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    letter-spacing: inherit;
    cursor: pointer;
  }

  .info-keyword::before {
    content: "#";
    color: var(--primary);
  }

  .info-keyword:focus-visible {
    outline: none;
  }

  .info-chips :global(.close-button) {
    width: var(--space-sm);
    height: var(--space-sm);
  }

  .info-chips :global(.close-button svg) {
    width: var(--space-xs);
    height: var(--space-xs);
  }

  .info-keyword-form {
    display: grid;
  }

  .info-section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
  }

  .info-section-head h3 {
    margin: 0;
  }

  .info-collections {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    color: var(--text);
    font-size: var(--fs-xs);
  }

  .info-collection {
    width: fit-content;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }

  .info-collection:hover,
  .info-collection:focus-visible {
    color: var(--primary);
    text-decoration: underline;
    text-underline-offset: var(--space-3xs);
  }

  .info-error {
    margin: 0;
    color: var(--error);
    font-size: var(--fs-xs);
  }

  .info-map {
    height: calc(var(--space-xl) * 5);
    margin-bottom: var(--space-xs);
  }

  .info-people {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2xs);
  }

  .info-person {
    display: grid;
    justify-items: center;
    gap: var(--space-3xs);
    width: var(--space-3xl);
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--text);
    cursor: pointer;
  }

  .info-person-face {
    width: 100%;
    aspect-ratio: 1;
    overflow: hidden;
    border: 1px solid transparent;
  }

  .info-person:hover .info-person-face,
  .info-person:focus-visible .info-person-face {
    border-color: var(--primary);
  }

  .info-person:focus-visible {
    outline: none;
  }

  .info-person-name {
    max-width: 100%;
    overflow: hidden;
    font: 500 var(--fs-3xs) / 1.2 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
