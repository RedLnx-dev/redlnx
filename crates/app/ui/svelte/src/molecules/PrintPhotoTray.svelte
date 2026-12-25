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
  import { untrack } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import PillSwitch from './PillSwitch.svelte';
  import { invoke, showToast, t } from '../lib/library-bridge.js';
  import {
    addPhotos,
    chooseSource,
    desk,
    photoName,
    setPrinted,
  } from '../lib/print/desk.svelte.js';
  import { carried, carryPhoto } from '../lib/print/handling.svelte.js';
  import { photoUrl, wantPhoto } from '../lib/print/photos.svelte.js';
  import { RowWindow } from '../lib/row-window.svelte.js';

  let { onfocusphoto, ondropphoto } = $props();

  let strip = $state(null);
  // A tile and the gap after it, once one is on screen to measure.
  let pitch = $state(0);
  let pitchGap = $state(0);
  const tiles = new RowWindow(6, true);

  const items = $derived(desk.doc.items);
  const includedCount = $derived(desk.printed.length);
  const hasView = $derived(Boolean(desk.wholeView));

  const [first, end] = $derived(pitch ? tiles.range(items.length, pitch) : [0, Math.min(items.length, 24)]);
  const shown = $derived(items.slice(first, end));

  $effect(() => {
    if (pitch || !strip || !items.length) return;
    const tile = strip.querySelector('.tile');
    if (!tile) return;
    pitchGap = parseFloat(getComputedStyle(strip).columnGap) || 0;
    pitch = tile.offsetWidth + pitchGap;
  });

  $effect(() => {
    const wanted = shown;
    let live = true;
    untrack(() => {
      for (const item of wanted) void wantPhoto(item, 160, () => live);
    });
    return () => (live = false);
  });

  async function pickMorePhotos() {
    try {
      const paths = await invoke('select_photo_files');
      if (!paths?.length) return;
      addPhotos(paths.map((path) => ({ path })));
    } catch (error) {
      showToast(String(error), 'error');
    }
  }

  function startCarry(event, item) {
    if (event.target.closest('.tile-toggle')) return;
    carryPhoto(event, item.key, (cellId) => ondropphoto?.(item.key, cellId));
  }
</script>

<section class="tray" aria-label={t('print.trayHeading')}>
  <div class="tray-bar">
    <div class="tray-start">
      {#if hasView}
        <PillSwitch
          label={t('print.source')}
          options={[
            { id: 'selected', label: t('print.sourceSelected') },
            { id: 'view', label: t('print.sourceView') },
            { id: 'picked', label: t('print.sourcePicked') },
          ]}
          value={desk.source}
          onchange={(source) => void chooseSource(source).catch((error) => showToast(String(error), 'error'))}
        />
      {/if}
      <span class="tray-count">{t('print.includedCount', { included: includedCount, total: items.length })}</span>
    </div>

    <div class="tray-actions">
      <Button size="sm" variant="ghost" onclick={pickMorePhotos}>
        <MenuIcon name="add" size={13} />
        {t('print.addPhotos')}
      </Button>
      {#if includedCount < items.length}
        <Button size="sm" variant="ghost" onclick={() => setPrinted(items.map((item) => item.key), true)}>
          {t('print.includeAll')}
        </Button>
      {/if}
      {#if includedCount > 0}
        <Button size="sm" variant="ghost" onclick={() => setPrinted(items.map((item) => item.key), false)}>
          {t('print.clearAll')}
        </Button>
      {/if}
    </div>
  </div>

  <div class="strip" bind:this={strip} use:tiles.attach>
    {#if first > 0}<span class="unseen" style:width={`${first * pitch - pitchGap}px`}></span>{/if}
    {#each shown as item (item.key)}
      {@const url = photoUrl(item, 160)}
      <div
        class="tile"
        class:excluded={!item.on}
        class:lifted={carried.key === item.key}
      >
        <button
          type="button"
          class="tile-body"
          title={photoName(item.asset)}
          aria-label={photoName(item.asset)}
          onclick={() => onfocusphoto?.(item.key)}
          onpointerdown={(event) => startCarry(event, item)}
        >
          {#if url}
            <img src={url} alt="" draggable="false" />
          {:else}
            <span class="tile-placeholder"></span>
          {/if}
          <span class="tile-name">{photoName(item.asset)}</span>
        </button>
        <button
          type="button"
          class="tile-toggle"
          class:on={item.on}
          aria-label={item.on ? t('print.excludePhoto') : t('print.includePhoto')}
          title={item.on ? t('print.excludePhoto') : t('print.includePhoto')}
          onclick={() => setPrinted([item.key], !item.on)}
        >
          <MenuIcon name={item.on ? 'check' : 'add'} size={11} />
        </button>
      </div>
    {/each}
    {#if end < items.length}<span class="unseen" style:width={`${(items.length - end) * pitch - pitchGap}px`}></span>{/if}
  </div>
</section>

<style>
  .tray {
    display: grid;
    grid-template-rows: auto auto;
    border-top: 1px solid var(--border);
    background: var(--bg-elevated);
  }
  .tray-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    padding: var(--space-2xs) var(--space-sm);
    border-bottom: 1px solid var(--border);
  }
  .tray-start,
  .tray-actions {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
  }
  .tray-count {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .strip {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    min-height: calc(var(--space-xl) * 2.5);
    padding: var(--space-xs) var(--space-sm);
    overflow-x: auto;
    overflow-y: hidden;
  }
  .unseen {
    flex: none;
  }
  .tile {
    position: relative;
    flex: none;
    width: calc(var(--space-xl) * 2.5);
    height: calc(var(--space-xl) * 2.1);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--media-bg);
    overflow: hidden;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      opacity var(--dur-fast) var(--ease-hover);
  }
  .tile:hover {
    border-color: var(--border-light);
  }
  .tile.excluded {
    opacity: 0.4;
  }
  .tile.lifted {
    opacity: 0.35;
    border-color: var(--primary);
  }
  .tile-body {
    position: relative;
    display: block;
    width: 100%;
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    cursor: grab;
    touch-action: none;
  }
  .tile-body:active {
    cursor: grabbing;
  }
  .tile-body img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    pointer-events: none;
  }
  .tile-placeholder {
    display: block;
    width: 100%;
    height: 100%;
    background: var(--media-bg-muted);
  }
  .tile-name {
    position: absolute;
    inset-inline: 0;
    bottom: 0;
    padding: var(--space-3xs) var(--space-2xs);
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    font: 600 var(--fs-4xs) / 1.2 var(--mono);
    overflow: hidden;
    text-align: start;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tile-toggle {
    position: absolute;
    top: var(--space-3xs);
    inset-inline-end: var(--space-3xs);
    display: grid;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    border: 1px solid var(--overlay-chip-border);
    border-radius: 50%;
    background: var(--overlay-chip-bg);
    color: var(--overlay-chip-text);
    cursor: pointer;
  }
  .tile-toggle.on {
    border-color: var(--primary);
    background: var(--primary);
    color: var(--primary-contrast);
  }
</style>
