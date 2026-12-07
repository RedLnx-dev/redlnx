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
  import { t } from '../lib/i18n.js';

  let { kind = 'internal', totalBytes = 0, freeBytes = 0, online = true } = $props();

  const KIND_KEY = {
    network: 'catalog.volumeKindNetwork',
    removable: 'catalog.volumeKindRemovable',
    external: 'catalog.volumeKindExternal',
  };
  const UNITS = ['B', 'KB', 'MB', 'GB', 'TB', 'PB'];
  const LOW_FREE_RATIO = 0.1;

  function scaleOf(bytes) {
    let value = Number(bytes) || 0;
    let unit = 0;
    while (value >= 1024 && unit < UNITS.length - 1) {
      value /= 1024;
      unit += 1;
    }
    return unit;
  }

  function inUnit(bytes, unit) {
    const value = (Number(bytes) || 0) / 1024 ** unit;
    return value.toFixed(value < 10 && unit > 2 ? 1 : 0);
  }

  const used = $derived(Math.max(0, totalBytes - freeBytes));
  const unit = $derived(scaleOf(totalBytes));
  const fill = $derived(totalBytes > 0 ? Math.min(100, (used / totalBytes) * 100) : 0);
  const low = $derived(totalBytes > 0 && freeBytes / totalBytes < LOW_FREE_RATIO);
  const hint = $derived(
    [
      KIND_KEY[kind] ? t(KIND_KEY[kind]) : '',
      totalBytes > 0
        ? t('catalog.volumeFree', { size: `${inUnit(freeBytes, unit)} ${UNITS[unit]}` })
        : '',
    ]
      .filter(Boolean)
      .join(', '),
  );
</script>

{#if totalBytes > 0}
  <span class="volume-size" class:offline={!online} title={hint}>
    {inUnit(used, unit)} / {inUnit(totalBytes, unit)} {UNITS[unit]}
  </span>
  <span class="volume-bar" class:low aria-hidden="true">
    <span class="volume-fill" class:full={fill >= 99.5} style:width={fill + '%'}></span>
  </span>
{/if}

<style>
  .volume-size {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: flex-end;
    min-width: 13ch;
    color: var(--text-muted);
    font: 500 var(--lib-sidebar-fs-capacity) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    letter-spacing: var(--track-dense);
    opacity: 0.6;
    white-space: nowrap;
  }

  .offline {
    opacity: 0.35;
  }

  .volume-bar {
    position: absolute;
    right: var(--space-3xs);
    bottom: 1px;
    left: var(--space-3xs);
    height: 7px;
    background: color-mix(in srgb, var(--border-light) 85%, transparent);
    border-radius: var(--radius-pill);
    box-shadow: inset 0 1px 0 var(--surface-inset);
    overflow: hidden;
  }

  .volume-fill {
    --meter-tone: var(--text-muted);
    display: block;
    height: 100%;
    background: linear-gradient(
      to right,
      var(--meter-tone),
      color-mix(in srgb, var(--meter-tone) 40%, var(--bg))
    );
    border-radius: var(--radius-pill) 0 0 var(--radius-pill);
    clip-path: polygon(0 0, 100% 0, calc(100% - 5px) 100%, 0 100%);
  }

  .volume-fill.full {
    border-radius: var(--radius-pill);
    clip-path: none;
  }

  .volume-bar.low .volume-fill {
    --meter-tone: var(--danger);
  }
</style>
