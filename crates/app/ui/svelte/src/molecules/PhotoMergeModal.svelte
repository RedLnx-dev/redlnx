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
  import ModalShell from './ModalShell.svelte';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import StatStrip from '../atoms/StatStrip.svelte';
  import Subsection from '../Subsection.svelte';
  import TabStrip from '../TabStrip.svelte';
  import ScopeCanvas from '../ScopeCanvas.svelte';
  import { invoke, listen, t, showToast, libraryCollectionAddAssets } from '../lib/library-bridge.js';
  import { formatWallClockTime } from '../lib/capture-wall-clock.js';
  import { librarySelectionSource } from '../lib/library-selection-bridge.js';
  import { librarySelection } from '../lib/library/library-selection.svelte.js';
  import { collectionSource } from '../lib/library/collection-membership.js';
  import { canMergePhotos } from '../lib/library/photo-merge.js';
  import { assetThumbnailUrl, requestAssetThumbnails } from '../lib/library/asset-thumbs.svelte.js';
  import { bumpLibraryData } from '../lib/library/library-filter.svelte.js';
  import { refreshJobs } from '../lib/jobs-store.svelte.js';

  let open = $state(false);
  let kind = $state('hdr');
  let items = $state([]);
  let projection = $state('cylindrical');
  let autoCrop = $state(true);
  let autoAlign = $state(true);
  let deghost = $state('medium');
  let autoTone = $state(true);
  let current = $state({ running: false, phase: '' });
  let summary = $state(null);
  let previewId = $state(null);
  let previewUrl = $state('');
  let histogram = $state(null);
  let loading = $state(false);
  let error = $state('');
  // A merge cannot be interrupted synchronously: an edit during a run cancels it
  // and the run restarts once the engine reports it has stopped.
  let restart = false;
  let imageRevision = 0;
  let collectionId = null;
  let selectionBefore = [];
  let onsaved = null;
  let published = null;

  const filename = (path) => basename(path);
  const folder = (path) => String(path || '').replace(/[\\/][^\\/]*$/, '');
  const signed = (value, digits = 0) => `${value > 0 ? '+' : value < 0 ? '−' : ''}${Math.abs(value).toFixed(digits)}`;
  const title = $derived(t(kind === 'panorama' ? 'catalog.panoramaMerge' : 'catalog.hdrMerge'));
  const saving = $derived(current.running && ['saving', 'registering'].includes(current.phase));
  const busy = $derived(current.running || loading);
  const ready = $derived(!busy && Boolean(previewId && previewUrl));
  const stages = {
    waiting: 'waiting', decode: 'decoding', decoding: 'decoding', aligning: 'aligning', matching: 'aligning',
    registration: 'aligning', features: 'aligning', deghosting: 'blending', seams: 'blending', blending: 'blending',
    merging: 'blending', writing: 'writing', rendering: 'rendering', saving: 'saving', registering: 'saving',
  };
  const phaseLabel = $derived(t(`catalog.mergePhase.${loading ? 'rendering' : stages[current.phase] || 'processing'}`));
  const indeterminate = $derived(loading || current.phase === 'rendering');
  const byCapture = (a, b) =>
    String(a.capture_ts ?? '').localeCompare(String(b.capture_ts ?? '')) || filename(a.path).localeCompare(filename(b.path));

  // HDR brackets read as offsets around their middle exposure, as shot.
  const sourceEv = $derived.by(() => {
    const ev = summary?.source_ev || [];
    if (ev.length !== items.length) return [];
    const middle = [...ev].sort((a, b) => a - b)[Math.floor(ev.length / 2)];
    return ev.map((value) => value - middle);
  });
  const captureTime = (asset) => (asset.capture_ts ? formatWallClockTime(asset.capture_ts) : '');
  const outputStats = $derived.by(() => {
    if (!summary?.width) return [];
    const stats = [
      { label: t('catalog.mergeSize'), value: `${summary.width} × ${summary.height}` },
      { label: 'MP', value: (summary.width * summary.height / 1e6).toFixed(1) },
    ];
    if (summary.source_ev?.length) {
      const range = Math.max(...summary.source_ev) - Math.min(...summary.source_ev);
      stats.push({ label: t('catalog.mergeRange'), value: `${range.toFixed(1)} EV` });
    }
    return stats;
  });
  const toneStats = $derived.by(() => {
    const tone = summary?.tone;
    if (!tone) return [];
    return [
      { label: t('manualEdit.basic.exposure'), value: `${signed(tone.exposure, 2)} EV` },
      { label: t('manualEdit.basic.highlights'), value: signed(tone.highlights) },
      { label: t('manualEdit.basic.shadows'), value: signed(tone.shadows) },
      { label: t('manualEdit.basic.whites'), value: signed(tone.whites) },
      { label: t('manualEdit.basic.blacks'), value: signed(tone.blacks) },
    ];
  });
  const projectionTabs = $derived([
    { key: 'cylindrical', label: t('catalog.mergeCylindrical') },
    { key: 'perspective', label: t('catalog.mergePerspective') },
  ]);
  const deghostTabs = $derived(['off', 'low', 'medium', 'high'].map((key) => ({ key, label: t(`catalog.mergeDeghostLevel.${key}`) })));

  function clearImage() {
    imageRevision += 1;
    if (previewUrl) URL.revokeObjectURL(previewUrl);
    previewUrl = '';
    previewId = null;
    histogram = null;
    loading = false;
  }

  async function measure(url, revision) {
    const image = await createImageBitmap(await (await fetch(url)).blob(), { resizeWidth: 512, resizeQuality: 'low' });
    const canvas = new OffscreenCanvas(image.width, image.height);
    const context = canvas.getContext('2d');
    context.drawImage(image, 0, 0);
    const { data } = context.getImageData(0, 0, image.width, image.height);
    const bins = { r: new Uint32Array(256), g: new Uint32Array(256), b: new Uint32Array(256) };
    for (let i = 0; i < data.length; i += 4) {
      bins.r[data[i]] += 1;
      bins.g[data[i + 1]] += 1;
      bins.b[data[i + 2]] += 1;
    }
    if (revision === imageRevision) histogram = bins;
  }

  async function loadPreview(id) {
    const revision = ++imageRevision;
    loading = true;
    try {
      const bytes = await invoke('photo_merge_preview', { previewId: id, autoTone });
      if (revision !== imageRevision || !open) return;
      if (previewUrl) URL.revokeObjectURL(previewUrl);
      previewUrl = URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: 'image/jpeg' }));
      previewId = id;
      void measure(previewUrl, revision).catch(() => {});
    } catch (failure) {
      if (revision === imageRevision) error = String(failure);
    } finally {
      if (revision === imageRevision) loading = false;
    }
  }

  async function run() {
    if (!open || !canMergePhotos(items)) return;
    if (current.running) {
      if (!saving) { restart = true; await cancel(); }
      return;
    }
    restart = false;
    previewId = null;
    error = '';
    current = { running: true, phase: 'waiting', done: 0, total: 100 };
    try {
      await invoke('photo_merge_prepare', {
        assetIds: items.map((item) => item.asset_id), kind,
        options: { panorama: { projection, auto_crop: autoCrop }, hdr: { auto_align: autoAlign, deghost } },
      });
      void refreshJobs();
    } catch (failure) { current = { running: false, phase: 'error' }; error = String(failure); }
  }

  function selectInLibrary(asset) {
    const previous = selectionBefore;
    librarySelectionSource.clearAssets();
    librarySelectionSource.selectAssets([asset]);
    return () => librarySelectionSource.selectAssets(previous);
  }

  async function publish(status) {
    const asset = status.asset;
    if (collectionId) {
      try { await libraryCollectionAddAssets(String(collectionId), [String(asset.asset_id)]); }
      catch (failure) { showToast(String(failure), 'error'); }
    }
    bumpLibraryData();
    const restore = onsaved ? onsaved(asset) : selectInLibrary(asset);
    showToast(t('catalog.mergeSaved', { name: filename(status.output) }), 'success', {
      action: t('catalog.mergeRestoreSelection'),
      onaction: restore,
    });
    if (status.error) showToast(status.error, 'warning');
    open = false;
    clearImage();
    current = { running: false, phase: '' };
  }

  async function acceptStatus(status) {
    current = status;
    if (status.running) return;
    void refreshJobs();
    if (status.asset) {
      if (published !== status.asset.asset_id) { published = status.asset.asset_id; await publish(status); }
      return;
    }
    if (restart) { await run(); return; }
    // A run that stops after the dialog closed leaves nothing cached behind.
    if (!open) {
      if (status.phase === 'error' && status.error) showToast(status.error, 'error');
      await invoke('photo_merge_discard', { previewId: status.preview_id ?? null });
      return;
    }
    error = status.phase === 'cancelled' ? '' : status.error || '';
    if (status.preview_id && status.phase === 'ready') {
      summary = status.summary;
      await loadPreview(status.preview_id);
    }
  }

  $effect(() => {
    const show = ({ detail }) => {
      if (saving) { open = true; return; }
      clearImage();
      kind = detail.kind;
      items = [...detail.assets].sort(byCapture);
      onsaved = detail.onsaved || null;
      collectionId = collectionSource().id;
      selectionBefore = Object.values(librarySelection.assets);
      summary = null;
      error = '';
      open = true;
      void requestAssetThumbnails(items);
      void run();
    };
    window.addEventListener('redlnx:photo-merge-open', show);
    let stopped = false;
    let unlisten;
    void listen('photo-merge-progress', ({ payload }) => {
      void acceptStatus(payload).catch((failure) => { error = String(failure); });
    }).then((stop) => { if (stopped) stop(); else unlisten = stop; });
    return () => { stopped = true; unlisten?.(); window.removeEventListener('redlnx:photo-merge-open', show); clearImage(); };
  });

  async function save() {
    if (!ready) return;
    current = { ...current, running: true, phase: 'saving', done: 0 };
    try {
      await invoke('photo_merge_save', { previewId, autoTone });
      void refreshJobs();
    } catch (failure) { current = { ...current, running: false, phase: 'error' }; error = String(failure); }
  }

  async function cancel() {
    try { await invoke('photo_merge_cancel'); }
    catch (failure) { error = String(failure); }
  }

  // A save in flight completes and still lands in the library.
  async function close() {
    const id = previewId;
    open = false;
    restart = false;
    clearImage();
    if (saving) return;
    if (current.running) await cancel();
    else await invoke('photo_merge_discard', { previewId: id }).catch(() => {});
  }

  function remove(id) {
    items = items.filter((item) => item.asset_id !== id);
    summary = null;
    void run();
  }

  function change(apply) {
    if (saving) return;
    apply();
    void run();
  }

  function changeTone(event) {
    autoTone = event.currentTarget.checked;
    if (previewId && !current.running) void loadPreview(previewId);
  }
</script>

<ModalShell {open} overlayClass="photo-merge-overlay" dialogClass="photo-merge-dialog" labelledby="photo-merge-title"
  onclose={() => void close()} closeOnBackdrop={false}>
  <header>
    <h2 id="photo-merge-title">{title}</h2>
    <CloseButton label={t('common.close')} onclick={() => void close()} />
  </header>
  <div class="body">
    <div class="stage">
      <div class="preview" class:stale={busy}>
        {#if previewUrl}<img src={previewUrl} alt={title} />{/if}
        {#if busy}
          <div class="progress" aria-live="polite">
            <span>{phaseLabel}</span>
            <progress max="100" value={indeterminate ? undefined : current.done || 0} aria-label={phaseLabel}></progress>
          </div>
        {:else if error && !previewUrl}
          <p class="error" role="alert">{error}</p>
        {/if}
      </div>
      <div class="chrome">
        <div class="identity">
          <span class="name" title={current.output}>{current.output ? filename(current.output) : title}</span>
          <span class="folder" title={current.output}>{folder(current.output || items[0]?.path)}</span>
        </div>
        {#if outputStats.length}
          <dl class="meta">
            {#each outputStats as stat (stat.label)}<div><dt>{stat.label}</dt><dd>{stat.value}</dd></div>{/each}
          </dl>
        {/if}
      </div>
    </div>
    <aside>
      <section>
        <Subsection labelKey="catalog.mergeSources">
          {#snippet trailing()}<span class="count">{items.length}</span>{/snippet}
        </Subsection>
        <ul class="sources">
          {#each items as item, index (item.asset_id)}
            <li title={item.path}>
              {#if assetThumbnailUrl(item)}<img src={assetThumbnailUrl(item)} alt="" />{:else}<span class="thumb"></span>{/if}
              <span class="source-text">
                <span class="name">{filename(item.path)}</span>
                <span class="detail">
                  {captureTime(item)}{#if sourceEv.length}<b>{signed(sourceEv[index], 1)} EV</b>{/if}
                </span>
              </span>
              {#if !saving && items.length > 2}
                <CloseButton label={t('catalog.mergeRemoveSource')} onclick={() => remove(item.asset_id)} />
              {/if}
            </li>
          {/each}
        </ul>
      </section>
      <section>
        <Subsection labelKey="catalog.mergeOptions" />
        {#if kind === 'panorama'}
          <span class="label">{t('catalog.mergeProjection')}</span>
          <TabStrip tabs={projectionTabs} active={projection} onselect={(key) => change(() => { projection = key; })} />
          <Checkbox label={t('catalog.mergeAutoCrop')} checked={autoCrop} disabled={saving}
            onchange={(event) => { const on = event.currentTarget.checked; change(() => { autoCrop = on; }); }} />
        {:else}
          <Checkbox label={t('catalog.mergeAutoAlign')} checked={autoAlign} disabled={saving}
            onchange={(event) => { const on = event.currentTarget.checked; change(() => { autoAlign = on; }); }} />
          <span class="label">{t('catalog.mergeDeghost')}</span>
          <TabStrip tabs={deghostTabs} active={deghost} onselect={(key) => change(() => { deghost = key; })} />
        {/if}
      </section>
      <section>
        <Subsection labelKey="catalog.mergeTone" />
        <Checkbox label={t('catalog.mergeAutoTone')} checked={autoTone} disabled={saving} onchange={changeTone} />
        {#if toneStats.length}
          <div class="tone" class:off={!autoTone}><StatStrip variant="table" stats={toneStats} /></div>
        {/if}
      </section>
      <section>
        <Subsection labelKey="manualEdit.sidebar.histogram" />
        <div class="histogram"><ScopeCanvas type="histogram" scopes={histogram ? { histogram } : null} visible={open} /></div>
      </section>
    </aside>
  </div>
  <footer>
    <div class="status">
      {#if error && previewUrl}<span class="error" role="alert">{error}</span>{/if}
    </div>
    <div class="actions">
      <Button onclick={() => void close()}>{t('common.cancel')}</Button>
      <Button variant="primary" disabled={!ready} onclick={() => void save()}>{t('catalog.mergeRun')}</Button>
    </div>
  </footer>
</ModalShell>

<style>
  :global(.photo-merge-overlay) { position: fixed; inset: 0; z-index: var(--z-modal); display: grid; place-items: center; padding: var(--space-sm); background: var(--modal-scrim); }
  :global(.photo-merge-dialog) { display: flex; flex-direction: column; gap: var(--space-sm); width: min(94vw, 88rem); height: min(92vh, 60rem); padding: var(--space-md); background: var(--bg-elevated); border: 1px solid var(--border-light); box-shadow: var(--brut-shadow); }
  header, footer, .actions { display: flex; align-items: center; gap: var(--space-sm); }
  header, footer { justify-content: space-between; }
  h2, p, ul, dl, dd { margin: 0; }
  h2 { font: 600 var(--fs-lg)/1.2 var(--mono); }
  .body { display: grid; grid-template-columns: minmax(0, 1fr) 20rem; gap: var(--space-sm); flex: 1; min-height: 0; }
  .stage { display: flex; flex-direction: column; min-width: 0; min-height: 0; background: var(--media-bg); }
  .preview { display: grid; place-items: center; flex: 1; min-height: 0; overflow: hidden; }
  .preview > * { grid-area: 1 / 1; }
  .preview img { width: 100%; height: 100%; min-height: 0; object-fit: contain; transition: opacity var(--dur-fast); }
  .preview.stale img { opacity: 0.35; }
  .progress { display: flex; flex-direction: column; gap: var(--space-xs); width: min(22rem, 70%); color: var(--text); font: var(--fs-sm)/1.4 var(--mono); text-align: center; }
  progress { width: 100%; height: var(--space-xs); accent-color: var(--primary); }
  .chrome { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: var(--space-sm); padding: var(--space-xs) var(--space-sm); border-top: 1px solid var(--border); background: var(--bg); }
  .identity { display: grid; gap: var(--space-3xs); min-width: 0; }
  .identity .name { color: var(--text-bright); font: 600 var(--fs-sm)/1.15 var(--mono); }
  .folder { color: var(--text-muted); font: var(--fs-2xs)/1.2 var(--mono); }
  .identity span { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .meta { display: flex; gap: var(--space-md); padding-left: var(--space-sm); border-left: 1px solid var(--border); }
  .meta div { display: grid; gap: var(--space-3xs); }
  .meta dt { color: var(--text-muted); font: 500 var(--fs-2xs)/1 var(--mono); letter-spacing: var(--track-snug); text-transform: uppercase; }
  .meta dd { color: var(--text-bright); font: 600 var(--fs-xs)/1 var(--mono); }
  aside { display: flex; flex-direction: column; gap: var(--space-md); min-height: 0; overflow-y: auto; padding-right: var(--space-2xs); }
  section { display: flex; flex-direction: column; gap: var(--space-xs); }
  .count { color: var(--text-bright); font: 600 var(--fs-2xs)/1 var(--mono); }
  .sources { display: flex; flex-direction: column; gap: var(--space-2xs); max-height: 18rem; overflow-y: auto; padding: 0; list-style: none; }
  .sources li { display: grid; grid-template-columns: 4rem minmax(0, 1fr) auto; align-items: center; gap: var(--space-xs); padding: var(--space-2xs); background: var(--bg-subtle); }
  .sources img, .thumb { width: 4rem; height: 3rem; object-fit: contain; background: var(--media-bg); }
  .source-text { display: grid; gap: var(--space-3xs); min-width: 0; font-family: var(--mono); }
  .source-text .name { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; color: var(--text); font-size: var(--fs-xs); }
  .detail { display: flex; justify-content: space-between; gap: var(--space-xs); color: var(--text-muted); font-size: var(--fs-2xs); }
  .detail b { color: var(--text-bright); font-weight: 600; }
  .label { color: var(--text-muted); font: var(--fs-2xs)/1.2 var(--mono); }
  .tone { transition: opacity var(--dur-fast); }
  .tone.off { opacity: 0.4; }
  .histogram { height: 7rem; }
  .error { color: var(--error); overflow-wrap: anywhere; font: var(--fs-xs)/1.4 var(--mono); }
  .preview .error { max-width: 70%; font-size: var(--fs-sm); text-align: center; }
  .status { min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .actions { flex-shrink: 0; }
  @media (max-width: 56rem) {
    .body { grid-template-columns: minmax(0, 1fr); grid-template-rows: minmax(0, 1fr) auto; }
    aside { max-height: 16rem; }
  }
</style>
