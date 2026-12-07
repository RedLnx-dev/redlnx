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
  import NavigatorViewport from './NavigatorViewport.svelte';
  import ZoomControls from './ZoomControls.svelte';
  import {
    fitPreviewZoom,
    getPreviewZoomState,
    oneToOnePreviewZoom,
    setPreviewZoom,
    subscribePreviewZoom,
  } from '../../features/manual-edit/preview-zoom.js';
  import { t } from './lib/i18n.js';
  import { manualEditStore } from './lib/store-bridge.js';
  import { createPreviewImageSource } from './lib/preview-image-source.svelte.js';
  import { displaySize } from '../../features/manual-edit/display-size.js';
  import { importThumbnail } from './lib/library-bridge.js';

  let { image = null, showLabel = true } = $props();
  let view = $state(getPreviewZoomState());
  let thumbnail = $state('');
  $effect(() => {
    const path = $manualEditStore.photoPath;
    thumbnail = '';
    if (!path) return;
    let current = true;
    importThumbnail(path, 'interactive').then((url) => {
      if (current) thumbnail = url || '';
    }).catch(() => {});
    return () => { current = false; };
  });
  // The size AFTER the frame orientation; the store's own width/height are the
  // sensor frame, which is landscape for every portrait photo ever shot. See
  // lib/preview-image-source.svelte.js for why a fallback is needed at all.
  const source = createPreviewImageSource(
    () => image,
    () => ({
      src: thumbnail,
      ...($manualEditStore.captureMetadata ? displaySize($manualEditStore) : {}),
    }),
  );

  function setCenter(center) {
    setPreviewZoom({ centerX: center.x, centerY: center.y });
  }

  // Handed over as a rectangle rather than a zoom factor: the factor can only be
  // worked out from the fitted size of the photo in the pane, which lives with
  // the zoom controller. See `zoomForBox` there for why the published viewport
  // cannot be used to derive it.
  function zoomToBox(rect) {
    if (!(rect.width > 0) || !(rect.height > 0)) return;
    setPreviewZoom({ box: rect });
  }

  onMount(() => subscribePreviewZoom((state) => (view = state)));
</script>

<section class="navigator-panel" aria-label={t('manualEdit.zoom.navigator')}>
  {#if showLabel}
    <span class="navigator-label">{t('manualEdit.zoom.navigator')}</span>
  {/if}
  <ZoomControls
    zoom={view.zoom}
    ready={view.ready}
    onfit={fitPreviewZoom}
    onone={() => oneToOnePreviewZoom()}
    onstep={(step) => setPreviewZoom({ step })}
  />
  <NavigatorViewport
    src={source.src}
    imageWidth={source.width}
    imageHeight={source.height}
    viewport={view.viewport}
    label={t('manualEdit.zoom.viewport')}
    oncenter={setCenter}
    onzoombox={zoomToBox}
    onreset={fitPreviewZoom}
  />
</section>

<style>
  .navigator-panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    padding-bottom: var(--space-xs);
    border-bottom: 1px solid var(--border);
  }
  .navigator-label {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }

</style>
