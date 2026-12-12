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
  import PillSwitch from './PillSwitch.svelte';
  import RangeSlider from './RangeSlider.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import Tooltip from '../atoms/Tooltip.svelte';
  import { exportSizeFromPixels, exportSizeInPixels } from '../lib/export-size.js';
  import {
    DEFAULT_EXPORT_MAX_SIZE_KB,
    MAX_EXPORT_MAX_SIZE_KB,
    formatHasSelectableOutputProfile,
    formatSupportsQuality,
    formatWritesPhysicalResolution,
    outputProfileForFormat,
  } from '../lib/export-options.js';

  // The size and format rows of the export dialog's label / control grid.
  let {
    tr,
    format = $bindable('jpg'),
    quality = $bindable(92),
    maxFileSizeKb = $bindable(0),
    maxDimension = $bindable(0),
    resolutionDpi = $bindable(300),
    outputProfile = $bindable('srgb'),
    maxDimensionKey = 'post.exportMaxEdge',
    showFormatProfile = true,
    showQuality = true,
    forceResolutionEnabled = false,
    sceneLinear = true,
    // XMP sidecars with the `crs:` settings beside the photos instead of rendered files.
    xmp = false,
    // The run leaves these settings out: the rows stay readable, not editable.
    off = false,
  } = $props();

  const resolutionEnabled = $derived(forceResolutionEnabled || formatWritesPhysicalResolution(format));
  const profileEnabled = $derived(formatHasSelectableOutputProfile(format));
  const effectiveOutputProfile = $derived(outputProfileForFormat(format, outputProfile));
  const maxSizeSupported = $derived(formatSupportsQuality(format));
  const maxSizeEnabled = $derived(maxSizeSupported && maxFileSizeKb > 0);
  let lastMaxSizeKb = $state(DEFAULT_EXPORT_MAX_SIZE_KB);
  let sizeUnit = $state('px');
  const physicalSize = $derived(Number(exportSizeFromPixels(maxDimension, sizeUnit, resolutionDpi).toFixed(2)));
  $effect(() => {
    if (maxFileSizeKb > 0) lastMaxSizeKb = maxFileSizeKb;
  });
  function setSize(value) {
    maxDimension = exportSizeInPixels(value, sizeUnit, resolutionDpi);
  }
  function setResolution(value) {
    const amount = physicalSize;
    resolutionDpi = Math.max(1, Math.min(65535, Math.round(Number(value) || 300)));
    if (sizeUnit !== 'px' && maxDimension > 0) setSize(amount);
  }
  function toggleMaxSize(checked) {
    maxFileSizeKb = checked ? lastMaxSizeKb : 0;
  }
  function inputMaxSize(value) {
    const parsed = Math.round(Number(value));
    if (Number.isFinite(parsed) && parsed >= 1) {
      maxFileSizeKb = Math.min(MAX_EXPORT_MAX_SIZE_KB, parsed);
    }
  }
  function commitMaxSize(event) {
    const parsed = Math.round(Number(event.currentTarget.value));
    maxFileSizeKb =
      Number.isFinite(parsed) && parsed >= 1
        ? Math.min(MAX_EXPORT_MAX_SIZE_KB, parsed)
        : lastMaxSizeKb;
    event.currentTarget.value = String(maxFileSizeKb);
  }
</script>

<span class="export-label" class:off>{tr('workbench.exportResize')}</span>
<div class="export-control" class:off inert={off}>
  <PillSwitch
    label={tr('workbench.exportResize')}
    options={[
      { id: 'original', label: tr('workbench.exportOriginalSize') },
      { id: 'edge', label: tr('workbench.exportLongEdge') },
    ]}
    value={maxDimension > 0 ? 'edge' : 'original'}
    onchange={(id) => (maxDimension = id === 'original' ? 0 : 2048)}
  />
  {#if maxDimension > 0}
    <input class="form-input number" type="number" min="0.01" step={sizeUnit === 'px' ? 1 : 0.1} value={physicalSize} aria-label={tr(maxDimensionKey)} onchange={(event) => setSize(event.currentTarget.value)} />
    <select class="kit-select" aria-label={tr('workbench.exportUnits')} bind:value={sizeUnit}><option value="px">px</option><option value="cm">cm</option><option value="in">in</option></select>
  {/if}
</div>

<span class="export-label" class:off>{tr('post.exportFormat')}</span>
<div class="export-control" class:off inert={off}>
  {#if showFormatProfile}
    <select class="kit-select" aria-label={tr('post.exportFormat')} bind:value={format}>
      <option value="jpg">JPG</option>
      <option value="webp">WebP</option>
      <option value="webp-lossless">WebP lossless</option>
      <option value="avif">AVIF</option>
      <option value="jxl">JPEG XL</option>
      <option value="png">PNG 8-bit</option>
      <option value="png16">PNG 16-bit</option>
      <option value="tiff">TIFF 16-bit</option>
      <option value="tiff32f" disabled={!sceneLinear}>TIFF 32-bit float</option>
      {#if xmp}<option value="xmp">{tr('post.exportFormatXmp')}</option>{/if}
    </select>
    {#if profileEnabled}
      <select class="kit-select" aria-label={tr('post.exportProfile')} bind:value={outputProfile}>
        <option value="srgb">sRGB</option>
        <option value="display-p3">Display P3</option>
        <option value="adobe-rgb">Adobe RGB</option>
        <option value="rec2020">Rec. 2020</option>
        <option value="prophoto">ProPhoto RGB</option>
      </select>
    {:else}
      <select class="kit-select" aria-label={tr('post.exportProfile')} value={effectiveOutputProfile} disabled>
        <option value="srgb">sRGB</option>
        <option value="rec2020">Rec. 2020 linear</option>
      </select>
    {/if}
  {/if}
  <label class="field">
    {#if resolutionEnabled}<span>{tr('post.exportDpi')}</span>{:else}<Tooltip text={tr('post.exportResolutionUnsupported')}><span>{tr('post.exportDpi')}</span></Tooltip>{/if}
    <input class="form-input dpi" type="number" min="1" max="65535" step="1" value={resolutionDpi} aria-label={tr('post.exportResolution')} onchange={(event) => setResolution(event.currentTarget.value)} disabled={!resolutionEnabled} />
  </label>
  {#if showFormatProfile}
    <span class="max-size">
      {#if maxSizeSupported}
        <Checkbox
          label={tr('post.exportMaxSize')}
          checked={maxSizeEnabled}
          onchange={(event) => toggleMaxSize(event.currentTarget.checked)}
        />
      {:else}
        <Tooltip text={tr('post.exportMaxSizeUnsupported')}>
          <Checkbox label={tr('post.exportMaxSize')} checked={false} disabled />
        </Tooltip>
      {/if}
      {#if maxSizeEnabled}
        <label class="field">
          <input
            class="form-input number"
            type="number"
            min="1"
            max={MAX_EXPORT_MAX_SIZE_KB}
            step="1"
            value={maxFileSizeKb}
            aria-label={tr('post.exportMaxSizeKb')}
            oninput={(event) => inputMaxSize(event.currentTarget.value)}
            onchange={commitMaxSize}
          />
          <span>{tr('post.exportMaxSizeUnit')}</span>
        </label>
      {/if}
    </span>
  {/if}
</div>

{#if showQuality}
  <span class="export-label" class:off={off || maxSizeEnabled}>{tr('post.exportQuality')}</span>
  <div class="export-control" class:off={off || maxSizeEnabled} inert={off || maxSizeEnabled}>
    <div class="quality">
      <RangeSlider quiet inline label={tr('post.exportQuality')} value={quality} min={40} max={100} disabled={off || maxSizeEnabled} oninput={(value) => (quality = value)} />
    </div>
  </div>
{/if}

<style>
  .off {
    opacity: 0.4;
  }

  .field {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    min-width: 0;
  }

  .field span {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .max-size {
    display: inline-flex;
    align-items: center;
    gap: var(--space-xs);
    margin-left: var(--space-xs);
  }

  .dpi {
    width: calc(var(--space-xl) * 2);
  }

  .number {
    width: calc(var(--space-xl) * 3);
  }

  /* Shorter than the row: a quality is read off the bar, not measured on it. */
  .quality {
    flex: 0 1 calc(var(--space-xl) * 12);
    min-width: 0;
  }
</style>
