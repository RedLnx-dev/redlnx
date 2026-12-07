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
  import { t } from '../lib/library-bridge.js';
  import Button from '../atoms/Button.svelte';

  let { preview, focusedPhotoId = '' } = $props();
  const PAGE_SIZE = 50;
  let page = $state(0);
  const rows = $derived(preview.photos.slice(page * PAGE_SIZE, (page + 1) * PAGE_SIZE));
  const pages = $derived(Math.ceil(preview.photos.length / PAGE_SIZE));
  $effect(() => {
    const index = preview.photos.findIndex((photo) => photo.photoId === focusedPhotoId);
    if (index >= 0) page = Math.floor(index / PAGE_SIZE);
  });

  function coordinates(value) {
    if (!value) return t('common.unavailable');
    const position = `${value.latitude.toFixed(6)}, ${value.longitude.toFixed(6)}`;
    return value.altitudeMeters === null ? position : `${position}, ${value.altitudeMeters.toFixed(1)} m`;
  }
</script>

<div class="preview" role="region" aria-label={t('catalog.gpxPreview')}>
  <table>
    <thead>
      <tr>
        <th>{t('catalog.gpxPhoto')}</th>
        <th>{t('catalog.gpxMatchTime')}</th>
        <th>{t('catalog.gpxMatch')}</th>
        <th>{t('catalog.gpxCoordinates')}</th>
      </tr>
    </thead>
    <tbody>
      {#each rows as photo (photo.photoId)}
        <tr class:kept={photo.existingGps && !photo.applicable} class:focused={photo.photoId === focusedPhotoId}>
          <td title={photo.path}>{photo.fileName}</td>
          <td>{photo.matchTime || t('catalog.timeSyncUnknown')}</td>
          <td>
            <span>{t(`catalog.gpxMatch_${photo.matchKind}`)}</span>
            {#if photo.existingGps && !photo.applicable}
              <small>{t('catalog.gpxGpsKept')}</small>
            {/if}
          </td>
          <td>{coordinates(photo.coordinates)}</td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>
{#if pages > 1}
  <nav aria-label={t('catalog.gpxPreview')}>
    <Button variant="ghost" size="sm" disabled={page === 0} onclick={() => (page -= 1)}>{t('workbench.previous')}</Button>
    <span>{t('workbench.page', { page: page + 1, pages })}</span>
    <Button variant="ghost" size="sm" disabled={page + 1 >= pages} onclick={() => (page += 1)}>{t('workbench.next')}</Button>
  </nav>
{/if}

<style>
  .preview {
    max-height: 40vh;
    overflow: auto;
    border: 1px solid var(--border);
  }
  .preview:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  table { width: 100%; border-collapse: collapse; font: var(--fs-xs) / 1.5 var(--mono); }
  th, td { padding: var(--space-xs); text-align: left; white-space: nowrap; }
  th {
    position: sticky;
    top: 0;
    background: var(--bg-subtle);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-transform: uppercase;
  }
  td { border-top: 1px solid var(--border); color: var(--text); font-variant-numeric: tabular-nums; }
  small { display: block; color: var(--text-muted); font-size: var(--fs-2xs); }
  .kept td { color: var(--text-muted); }
  .focused td { background: var(--primary-bg); }
  nav { display: flex; align-items: center; justify-content: space-between; gap: var(--space-sm); font: var(--fs-xs) / 1 var(--mono); color: var(--text-muted); }
</style>
