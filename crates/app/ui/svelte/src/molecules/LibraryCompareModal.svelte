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
  import ModalShell from './ModalShell.svelte';
  import {
    t,
    libraryPreviewLarge,
    libraryPreviewLargeUrl,
    previewVariantId,
  } from '../lib/library-bridge.js';

  let { open, items = [], onclose } = $props();
  let ordered = $state([]);
  let sourceRevision = $state(0);
  let zoom = $state(1);
  let pan = $state({ x: 0, y: 0 });
  let dragging = null;
  let error = $state('');
  let token = 0;

  $effect(() => {
    if (!open || items.length !== 2) return;
    ordered = [...items];
    zoom = 1;
    pan = { x: 0, y: 0 };
    error = '';
    const current = ++token;
    Promise.all(
      items.map((item) =>
        libraryPreviewLarge(item.asset_id, 'interactive', undefined, previewVariantId(item)),
      ),
    )
      .then(() => {
        if (current === token) sourceRevision += 1;
      })
      .catch((failure) => { if (current === token) error = String(failure); });
  });

  function sourceFor(item) {
    void sourceRevision;
    return libraryPreviewLargeUrl(item.asset_id, previewVariantId(item));
  }

  function swap() { ordered = [ordered[1], ordered[0]]; }
  function wheel(event) {
    event.preventDefault();
    zoom = Math.min(8, Math.max(1, zoom * (event.deltaY < 0 ? 1.15 : 0.87)));
    if (zoom === 1) pan = { x: 0, y: 0 };
  }
  function pointerDown(event) {
    event.currentTarget.setPointerCapture(event.pointerId);
    dragging = { id: event.pointerId, x: event.clientX, y: event.clientY, start: { ...pan } };
  }
  function pointerMove(event) {
    if (!dragging || dragging.id !== event.pointerId || zoom === 1) return;
    pan = { x: dragging.start.x + event.clientX - dragging.x, y: dragging.start.y + event.clientY - dragging.y };
  }
  function pointerUp(event) { if (dragging?.id === event.pointerId) dragging = null; }
  function reset() { zoom = 1; pan = { x: 0, y: 0 }; }
  const filename = (item) => basename(item?.path);
</script>

<ModalShell
  open={open && ordered.length === 2}
  overlayClass="compare-overlay"
  dialogClass="compare library-compare-modal"
  labelledby="compare-title"
  {onclose}
  closeOnBackdrop={false}
  closeOnEscape={false}
>
      <header>
        <div><p>{t('catalog.compareKicker')}</p><h2 id="compare-title">{t('catalog.compareTitle')}</h2></div>
        <div class="actions">
          <span>{Math.round(zoom * 100)}%</span>
          <Button size="sm" variant="secondary" onclick={reset}>{t('catalog.compareReset')}</Button>
          <Button size="sm" variant="secondary" onclick={swap}>{t('catalog.compareSwap')}</Button>
          <CloseButton label={t('common.close')} onclick={onclose} />
        </div>
      </header>
      {#if error}<p class="error">{error}</p>{/if}
      <div class="panes" onwheel={wheel}>
        {#each ordered as item, index (item.variant_id || item.asset_id)}
          <article class="pane">
            <div class="label"><b>{index === 0 ? 'X' : 'Y'}</b><span>{filename(item)}</span></div>
            <div class="viewport" role="application" aria-label={t('catalog.comparePanArea', { side: index === 0 ? 'X' : 'Y' })} onpointerdown={pointerDown} onpointermove={pointerMove} onpointerup={pointerUp} onpointercancel={pointerUp}>
              {#if sourceFor(item)}
                <img src={sourceFor(item)} alt={filename(item)} draggable="false" style:transform={`translate3d(${pan.x}px, ${pan.y}px, 0) scale(${zoom})`} />
              {:else}<p>{t('catalog.compareLoading')}</p>{/if}
            </div>
          </article>
        {/each}
      </div>
      <footer>{t('catalog.compareHint')}</footer>
</ModalShell>

<style>
  :global(.compare-overlay) { position: fixed; inset: 0; z-index: var(--z-modal); display: grid; place-items: center; padding: var(--space-sm); background: var(--modal-scrim); }
  :global(.library-compare-modal) { display: flex; flex-direction: column; gap: var(--space-sm); width: min(96vw, 100rem); height: min(92vh, 62rem); padding: var(--space-sm); border: 1px solid var(--border-light); background: var(--bg-elevated); box-shadow: var(--brut-shadow); }
  header, .actions, .label { display: flex; align-items: center; }
  header { justify-content: space-between; gap: var(--space-sm); }
  header p, h2, .error { margin: 0; }
  header p { color: var(--text-muted); font: 600 var(--fs-2xs)/1 var(--mono); letter-spacing: var(--track-caps); text-transform: uppercase; }
  h2 { color: var(--text-bright); font-size: var(--fs-lg); }
  .actions { gap: var(--space-2xs); }
  .actions > span { color: var(--text-muted); font: var(--fs-xs)/1 var(--mono); }
  .panes { display: grid; grid-template-columns: 1fr 1fr; flex: 1; min-height: 0; gap: 0; overflow: hidden; background: var(--border); }
  .pane { display: flex; flex-direction: column; min-width: 0; min-height: 0; border-inline-end: 1px solid var(--border); background: var(--media-bg); }
  .pane:last-child { border-inline-end: 0; }
  .label { gap: var(--space-xs); padding: var(--space-2xs) var(--space-xs); border-bottom: 1px solid var(--border); color: var(--text-muted); font: var(--fs-xs)/1 var(--mono); }
  .label b { color: var(--primary); }
  .label span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .viewport { position: relative; flex: 1; min-height: 0; overflow: hidden; display: grid; place-items: center; cursor: grab; touch-action: none; }
  .viewport:active { cursor: grabbing; }
  img { width: 100%; height: 100%; object-fit: contain; transform-origin: center; will-change: transform; user-select: none; }
  .viewport p, footer { color: var(--text-muted); font: var(--fs-xs)/1.4 var(--mono); }
  .error { color: var(--error); }
  footer { text-align: center; }
  @media (max-width: 52rem) { .panes { grid-template-columns: 1fr; grid-template-rows: 1fr 1fr; } header { align-items: flex-start; } .actions { flex-wrap: wrap; justify-content: flex-end; } }
</style>
