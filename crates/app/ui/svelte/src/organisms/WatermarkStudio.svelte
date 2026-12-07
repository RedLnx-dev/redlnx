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
  import FieldGroup from '../atoms/FieldGroup.svelte';
  import Modal from '../molecules/Modal.svelte';
  import WatermarkCanvas from '../molecules/WatermarkCanvas.svelte';
  import WatermarkLayerFields from '../molecules/WatermarkLayerFields.svelte';
  import WatermarkLayerList from '../molecules/WatermarkLayerList.svelte';
  import WatermarkLibraryList from '../molecules/WatermarkLibraryList.svelte';
  import {
    assetPortrait,
    draggedPlacement,
    fromWireDefinition,
    layerIndex,
    newTextLayer,
    normalizeDefinition,
    portraitOf,
    toWireDefinition,
    withLayerAdded,
    withLayerMoved,
    withLayerRemoved,
  } from '../lib/watermark.js';
  import {
    PORTRAIT_LONG_EDGE,
    THUMB_LONG_EDGE,
    thumbKey,
    watermarkThumb,
  } from '../lib/watermark-thumbs.js';
  import {
    pickImageFile,
    watermarkAssetImport,
    watermarkAssetsList,
    watermarkCheck,
    watermarkDefinitionDelete,
    watermarkDefinitionDuplicate,
    watermarkDefinitionSave,
    watermarkDefinitionsList,
    watermarkFontsList,
    watermarkPackageExport,
    watermarkPackageImport,
    watermarkPreview,
  } from '../lib/watermark-bridge.js';
  import { migrateLegacyWatermarks } from '../lib/watermark-migration.js';
  import { createDevelopAutosaveController } from '../../features/manual-edit/autosave-controller.js';
  import { jpegBytesToDataUrl } from '../../features/manual-edit/api.js';
  import { invoke } from '../../core/tauri.js';
  import { showToast } from '../../shared/toast.js';

  let { label } = $props();

  let definitions = $state([]);
  let unreadable = $state([]);
  let migrated = $state([]);
  let selectedName = $state('');
  let draft = $state(null);
  let storedName = $state('');
  let storedWire = $state('');
  let activeLayer = $state(0);
  let hoverLayer = $state(-1);
  let assets = $state([]);
  let fonts = $state([]);
  let ground = $state('light');
  let preview = $state(null);
  let previewBusy = $state(false);
  let notes = $state([]);
  let check = $state({ errors: [], warnings: [] });
  let confirmDelete = $state(false);
  let anchor = $state(null);
  let thumbs = $state({});

  const layers = $derived(draft?.layers ?? []);
  const activeIndex = $derived(layerIndex(activeLayer, layers.length));
  const current = $derived(layers[activeIndex] ?? null);
  const previewSrc = $derived(preview ? jpegBytesToDataUrl(new Uint8Array(preview.jpeg)) : '');

  const libraryKey = (definition) => thumbKey(definition, ground, THUMB_LONG_EDGE);
  const layerKey = (layer) => thumbKey(portraitOf(layer), ground, PORTRAIT_LONG_EDGE);
  const assetKey = (reference) => thumbKey(assetPortrait(reference), ground, PORTRAIT_LONG_EDGE);

  const autosave = createDevelopAutosaveController({
    getSnapshot: pendingWrite,
    persist: write,
    onError: (error) => showToast(String(error), 'error', { persistent: true }),
  });

  function pendingWrite() {
    const name = draft?.name.trim();
    if (!name) return null;
    const wire = toWireDefinition({ ...draft, name });
    const json = JSON.stringify(wire);
    return json === storedWire ? null : { name, previous: storedName, wire, json };
  }

  async function write(snapshot) {
    const stored = await watermarkDefinitionSave(snapshot.wire, snapshot.previous || null);
    const saved = fromWireDefinition(stored ?? snapshot.wire);
    storedName = saved.name;
    storedWire = snapshot.json;
    selectedName = saved.name;
    const others = definitions.filter(
      (entry) => entry.name !== saved.name && entry.name !== snapshot.previous,
    );
    definitions = [...others, saved].sort((left, right) =>
      left.name.toLowerCase().localeCompare(right.name.toLowerCase()),
    );
    return { stillCurrent: pendingWrite() === null };
  }

  function adopt(definition) {
    draft = definition ? normalizeDefinition(definition) : null;
    selectedName = definition?.name ?? '';
    storedName = selectedName;
    storedWire = definition ? JSON.stringify(toWireDefinition(definition)) : '';
    activeLayer = 0;
  }

  async function load(keepName = selectedName) {
    const listing = await watermarkDefinitionsList().catch(() => null);
    if (!listing) return;
    unreadable = listing.unreadable || [];
    let rows = (listing.definitions || []).map(fromWireDefinition);
    migrated = await migrateLegacyWatermarks(rows).catch(() => []);
    if (migrated.length) {
      const again = await watermarkDefinitionsList().catch(() => null);
      if (again) rows = (again.definitions || []).map(fromWireDefinition);
    }
    definitions = rows;
    adopt(definitions.find((entry) => entry.name === keepName) ?? definitions[0] ?? null);
  }

  async function refreshAssets() {
    assets = await watermarkAssetsList().catch(() => assets);
  }

  $effect(() => {
    void load('');
    void refreshAssets();
    watermarkFontsList()
      .then((rows) => (fonts = rows || []))
      .catch(() => {});
  });

  $effect(() => {
    const key = (event) => event.pointerId ?? 'pointer';
    const begin = (event) => {
      if (anchor?.contains(event.target)) autosave.beginGesture(key(event));
    };
    const settle = (event) => autosave.endGesture(key(event));
    window.addEventListener('pointerdown', begin);
    window.addEventListener('pointerup', settle);
    window.addEventListener('pointercancel', settle);
    return () => {
      window.removeEventListener('pointerdown', begin);
      window.removeEventListener('pointerup', settle);
      window.removeEventListener('pointercancel', settle);
      autosave.releaseGestures();
      void autosave.flush().catch(() => {});
    };
  });

  $effect(() => {
    const which = ground;
    for (const definition of definitions) {
      fill(definition, libraryKey(definition), which, THUMB_LONG_EDGE);
    }
    for (const layer of layers) {
      fill(portraitOf(layer), layerKey(layer), which, PORTRAIT_LONG_EDGE);
    }
    for (const reference of assets) {
      fill(assetPortrait(reference), assetKey(reference), which, PORTRAIT_LONG_EDGE);
    }
  });

  function fill(definition, key, which, longEdge) {
    watermarkThumb(definition, which, longEdge).then((thumb) => {
      if (thumb?.boxes?.length) thumbs[key] = thumb;
    });
  }

  $effect(() => {
    if (!draft || !draft.layers.length) {
      preview = null;
      notes = [];
      previewBusy = false;
      return;
    }
    const wire = toWireDefinition(draft);
    const which = ground;
    let live = true;
    previewBusy = true;
    const timer = setTimeout(() => {
      watermarkPreview(wire, which, 1.5)
        .then((frame) => {
          if (!live) return;
          preview = frame;
          notes = frame?.notes || [];
        })
        .catch((error) => {
          if (live) notes = [String(error)];
        })
        .finally(() => {
          if (live) previewBusy = false;
        });
    }, 180);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  });

  $effect(() => {
    if (!selectedName) {
      check = { errors: [], warnings: [] };
      return;
    }
    let live = true;
    watermarkCheck(selectedName)
      .then((result) => {
        if (live) check = result ?? { errors: [], warnings: [] };
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  function edit(patch) {
    draft = normalizeDefinition({ ...draft, ...patch });
    autosave.noteEdit();
  }

  function editLayer(index, layer) {
    edit({ layers: layers.map((entry, at) => (at === index ? layer : entry)) });
  }

  function addLayer(kind) {
    const next = withLayerAdded(layers, kind);
    activeLayer = next.active;
    edit({ layers: next.layers });
  }

  function removeLayer(index) {
    const next = withLayerRemoved(layers, index);
    activeLayer = next.active;
    edit({ layers: next.layers });
  }

  function moveLayer(from, to) {
    const next = withLayerMoved(layers, from, to);
    activeLayer = next.active;
    edit({ layers: next.layers });
  }

  function dragLayer(index, deltaX, deltaY) {
    const layer = layers[index];
    if (!layer) return;
    editLayer(index, { ...layer, placement: draggedPlacement(layer.placement, deltaX, deltaY) });
  }

  async function create() {
    await autosave.flush().catch(() => {});
    const base = label('post.watermarkNewName');
    let name = base;
    let suffix = 2;
    while (definitions.some((entry) => entry.name === name)) {
      name = `${base} ${suffix}`;
      suffix += 1;
    }
    try {
      await watermarkDefinitionSave(toWireDefinition({ name, layers: [newTextLayer()] }), null);
      await load(name);
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  async function duplicate() {
    if (!selectedName) return;
    await autosave.flush().catch(() => {});
    try {
      const stored = await watermarkDefinitionDuplicate(selectedName);
      await load(stored?.name ?? selectedName);
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  async function remove() {
    confirmDelete = false;
    if (!selectedName) return;
    const doomed = selectedName;
    autosave.markClean();
    storedWire = '';
    draft = null;
    try {
      await watermarkDefinitionDelete(doomed);
      await load('');
    } catch (error) {
      showToast(String(error), 'error');
      await load(doomed);
    }
  }

  async function pick(name) {
    if (name === selectedName) return;
    await autosave.flush().catch(() => {});
    adopt(definitions.find((entry) => entry.name === name) ?? null);
  }

  async function importAsset() {
    const picked = await pickImageFile([
      { name: 'Image', extensions: ['png', 'webp', 'jpg', 'jpeg', 'tif', 'tiff'] },
    ]).catch(() => null);
    if (!picked) return;
    try {
      const stored = await watermarkAssetImport(picked);
      await refreshAssets();
      if (current?.kind === 'image') editLayer(activeIndex, { ...current, reference: stored });
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  async function exportPackage() {
    if (!selectedName) return;
    await autosave.flush().catch(() => {});
    const destination = await invoke('select_folder').catch(() => null);
    if (!destination) return;
    try {
      const written = await watermarkPackageExport(selectedName, destination);
      showToast(label('post.watermarkPackaged', { path: written }), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  async function importPackage() {
    const picked = await pickImageFile([
      { name: 'RedLnx watermark', extensions: ['zip'] },
    ]).catch(() => null);
    if (!picked) return;
    try {
      const stored = await watermarkPackageImport(picked);
      await refreshAssets();
      await load(stored?.name ?? '');
      showToast(label('post.watermarkImported', { name: stored?.name ?? '' }), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    }
  }
</script>

<article class="watermark-studio surface-panel" bind:this={anchor} id="watermark-module">
  <header class="studio-head">
    <p class="studio-title">{label('settings.watermark')}</p>
    <p class="setting-desc">{label('settings.watermarkDesc')}</p>
  </header>

  <div class="studio">
    <aside class="library">
      <WatermarkLibraryList
        tr={label}
        {definitions}
        {selectedName}
        {thumbs}
        {unreadable}
        {migrated}
        thumbKeyOf={libraryKey}
        onpick={pick}
        onnew={create}
        onduplicate={duplicate}
        ondelete={() => (confirmDelete = true)}
        onexport={exportPackage}
        onimport={importPackage}
      />
    </aside>

    <section class="stage">
      {#if draft}
        {#snippet nameField()}
          <input
            class="form-input name-field"
            type="text"
            spellcheck="false"
            aria-label={label('post.watermarkName')}
            placeholder={label('post.watermarkName')}
            value={draft.name}
            oninput={(event) => edit({ name: event.currentTarget.value })}
            onblur={() => draft.name.trim() || edit({ name: storedName })}
          />
        {/snippet}

        <WatermarkCanvas
          lead={nameField}
          tr={label}
          src={previewSrc}
          width={preview?.width ?? 0}
          height={preview?.height ?? 0}
          placed={preview?.placed ?? []}
          {activeIndex}
          hoverIndex={hoverLayer}
          {ground}
          busy={previewBusy}
          onground={(value) => (ground = value)}
          onselect={(index) => (activeLayer = index)}
          onhover={(index) => (hoverLayer = index)}
          ondrag={dragLayer}
        />

        {#each notes as note (note)}
          <p class="line warning">{note}</p>
        {/each}
        {#each check.errors as error (error)}
          <p class="line error" role="alert">{error}</p>
        {/each}
      {:else}
        <p class="line stage-empty">{label('post.watermarkPickOne')}</p>
      {/if}
    </section>

    {#if draft}
      <aside class="inspector">
        <FieldGroup title={label('post.watermarkSectionLayers')}>
          <WatermarkLayerList
            tr={label}
            {layers}
            {activeIndex}
            {thumbs}
            hoverIndex={hoverLayer}
            thumbKeyOf={layerKey}
            onselect={(index) => (activeLayer = index)}
            onhover={(index) => (hoverLayer = index)}
            onadd={addLayer}
            onremove={removeLayer}
            onmove={moveLayer}
          />
        </FieldGroup>

        {#if current}
          <WatermarkLayerFields
            tr={label}
            layer={current}
            {assets}
            {fonts}
            {thumbs}
            thumbKeyOf={assetKey}
            onchange={(layer) => editLayer(activeIndex, layer)}
            onimport={importAsset}
          />
        {/if}
      </aside>
    {/if}
  </div>
</article>

<Modal
  open={confirmDelete}
  kicker={label('settings.watermark')}
  title={label('post.watermarkDeleteConfirmTitle')}
  message={label('post.watermarkDeleteConfirmBody', { name: selectedName })}
  confirmLabel={label('post.watermarkDelete')}
  cancelLabel={label('common.cancel')}
  onconfirm={remove}
  oncancel={() => (confirmDelete = false)}
/>

<style>
  .watermark-studio {
    position: relative;
    display: grid;
    grid-column: 1 / -1;
    gap: var(--space-md);
    padding: var(--space-md);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .studio-head {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .studio-title {
    margin: 0;
    color: var(--primary);
    font-size: var(--fs-sm);
    font-weight: 700;
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .studio {
    display: grid;
    grid-template-columns: 240px minmax(0, 1fr) 320px;
    grid-template-areas: "library stage inspector";
    gap: var(--space-md);
    align-items: start;
  }

  .library {
    grid-area: library;
  }

  .stage {
    grid-area: stage;
  }

  .inspector {
    grid-area: inspector;
  }

  .library,
  .stage,
  .inspector {
    display: grid;
    gap: var(--space-md);
    min-width: 0;
  }

  .name-field {
    flex: 1;
    max-width: 380px;
    font-weight: 700;
  }

  .line {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .line.warning {
    color: var(--warning);
  }

  .line.error {
    color: var(--error);
  }

  .stage-empty {
    padding: var(--space-lg) 0;
    text-align: center;
  }

  @media (max-width: 1200px) {
    .studio {
      grid-template-columns: 240px minmax(0, 1fr);
      grid-template-areas:
        "library stage"
        "inspector inspector";
    }
  }

  @media (max-width: 900px) {
    .studio {
      grid-template-columns: minmax(0, 1fr);
      grid-template-areas:
        "library"
        "stage"
        "inspector";
    }
  }
</style>
