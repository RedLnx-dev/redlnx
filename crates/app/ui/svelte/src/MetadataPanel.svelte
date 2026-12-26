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
  import { photoEdit } from './lib/store-bridge.js';
  import Tooltip from './atoms/Tooltip.svelte';
  import {
    formatCaptureTime,
    formatShutter,
    manualEditPhotoInfo,
    renderVersionInfo,
  } from './manual-edit-photo-info.js';
  import { t } from './lib/i18n.js';

  const empty = '—';
  const info = $derived(manualEditPhotoInfo(photoEdit));
  const renderInfo = $derived(renderVersionInfo(photoEdit));

  function value(input) {
    return input === null || input === undefined || input === '' ? empty : String(input);
  }

  function decimal(input) {
    const number = Number(input);
    if (!Number.isFinite(number)) return empty;
    return Number.isInteger(number) ? String(number) : number.toFixed(1);
  }

  function dimensions(metadata) {
    const width = Number(metadata?.display_width);
    const height = Number(metadata?.display_height);
    return width > 0 && height > 0 ? `${width} × ${height} px` : empty;
  }

  const rows = $derived([
    { id: 'camera', label: t('catalog.infoCamera'), value: value(info.camera) },
    { id: 'lens', label: t('catalog.infoLens'), value: value(info.lens) },
    {
      id: 'iso',
      label: t('catalog.infoIso'),
      value: value(photoEdit.adjustments?.iso),
    },
    {
      id: 'shutter',
      label: t('catalog.infoShutter'),
      value: formatShutter(photoEdit.adjustments?.exposure_time),
    },
    {
      id: 'aperture',
      label: t('catalog.infoAperture'),
      value: photoEdit.adjustments?.aperture
        ? `f/${Number(photoEdit.adjustments.aperture).toFixed(1)}`
        : empty,
    },
    {
      id: 'focal',
      label: t('catalog.infoFocal'),
      value: photoEdit.adjustments?.focal_length
        ? `${decimal(photoEdit.adjustments.focal_length)} mm`
        : empty,
    },
    {
      id: 'captured',
      label: t('catalog.infoDate'),
      value: formatCaptureTime(info.captured),
    },
    {
      id: 'dimensions',
      label: t('catalog.infoDimensions'),
      value: dimensions(photoEdit.captureMetadata),
    },
    {
      id: 'filename',
      label: t('manualEdit.metadata.fileName'),
      value: value(info.filename),
    },
    ...(renderInfo.saved != null || renderInfo.current != null
      ? [
          {
            id: 'render',
            label: t('manualEdit.metadata.renderVersion'),
            value: renderInfo.older
              ? `${renderInfo.saved} > ${renderInfo.current}`
              : String(renderInfo.saved ?? renderInfo.current),
            warn: renderInfo.older,
            tooltip: renderInfo.older
              ? t('manualEdit.chrome.renderVersionChanged', {
                  saved: renderInfo.saved,
                  current: renderInfo.current,
                })
              : '',
          },
        ]
      : []),
  ]);
</script>

<dl class="metadata">
  {#each rows as row (row.id)}
    <div class="metadata-row">
      <dt>{row.label}</dt>
      <dd class:warn={row.warn}>
        {#if row.tooltip}
          <Tooltip text={row.tooltip} placement="left">
            <span>{row.value}</span>
          </Tooltip>
        {:else}
          {row.value}
        {/if}
      </dd>
    </div>
  {/each}
</dl>

<style>
  .metadata {
    display: grid;
    gap: var(--space-3xs);
    margin: 0;
  }

  .metadata-row {
    display: grid;
    grid-template-columns: minmax(0, 2fr) minmax(0, 3fr);
    align-items: baseline;
    gap: var(--space-sm);
    min-width: 0;
    padding: var(--space-2xs) 0;
    border-bottom: 1px solid var(--border);
  }

  .metadata-row:last-child {
    border-bottom: 0;
  }

  dt {
    color: var(--text-muted);
    font: 500 var(--fs-xs) / 1.35 var(--mono);
  }

  dd {
    min-width: 0;
    margin: 0;
    overflow: hidden;
    color: var(--text-bright);
    font: 600 var(--fs-xs) / 1.35 var(--mono);
    text-align: right;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  dd.warn {
    color: var(--warning);
  }
</style>
