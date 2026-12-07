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
  import { importThumbnail, libraryThumbnail } from '../lib/library-bridge.js';
  import { ICONS } from '../../icons.js';

  // `onmissing`: the photo turned out to have no preview to show.
  let { photo, label = '', priority = 'visible', onmissing } = $props();
  let root = $state(null);
  let src = $state('');
  const path = $derived(typeof photo === 'string' ? photo : photo?.path || '');

  $effect(() => {
    const currentPath = path;
    const assetId = typeof photo === 'object' ? photo?.asset_id : null;
    // The photo shown stays until the next is loaded: a fast run of photos
    // would otherwise blink through empty frames.
    if (!root || !currentPath) {
      src = '';
      return;
    }
    let live = true;
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return;
      observer.disconnect();
      const isCurrent = () => live && path === currentPath;
      const request = assetId
        ? libraryThumbnail(assetId, priority, isCurrent)
        : importThumbnail(currentPath, priority, isCurrent);
      request
        .then((url) => {
          if (!live) return;
          src = url || '';
          if (!url) onmissing?.();
        })
        .catch(() => { if (live) onmissing?.(); });
    });
    observer.observe(root);
    return () => { live = false; observer.disconnect(); };
  });
</script>

<span class="photo-preview" bind:this={root}>
  {#if src}<img {src} alt={label} loading="lazy" />
  {:else}<span aria-hidden="true">{@html ICONS.photo(20)}</span>{/if}
</span>

<style>
  .photo-preview {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    color: var(--text-muted);
  }
  img { width: 100%; height: 100%; object-fit: cover; }
</style>
