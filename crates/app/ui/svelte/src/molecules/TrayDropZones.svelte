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

<script module>
  const ZONES = ['left', 'bottom', 'right'];
</script>

<script>
  import { t } from '../lib/library-bridge.js';
  import { DOCK_ZONES, trayDock } from '../lib/tray-dock.svelte.js';
</script>

{#if trayDock.dragging}
  <div
    class="tray-zones"
    style:--zone-side={`${DOCK_ZONES.side * 100}%`}
    style:--zone-bottom={`${DOCK_ZONES.bottom * 100}%`}
    aria-hidden="true"
  >
    {#each ZONES as zone (zone)}
      <span class="tray-zone zone-{zone}" class:hot={trayDock.target === zone}>
        <span class="tray-zone-label">{t(`manualEdit.selectionTray.dock${zone}`)}</span>
      </span>
    {/each}
  </div>
{/if}

<style>
  .tray-zones {
    position: absolute;
    inset: 0;
    z-index: var(--z-float);
    pointer-events: none;
  }

  .tray-zone {
    position: absolute;
    display: grid;
    place-items: center;
    border: 1px dashed var(--border-light);
    border-radius: var(--radius);
    background: var(--overlay-chip-bg-soft);
    opacity: 0.55;
    transition:
      opacity var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-hover),
      background var(--dur-fast) var(--ease-hover);
  }

  .tray-zone.hot {
    border-color: var(--primary);
    border-style: solid;
    background: var(--primary-bg);
    opacity: 1;
  }

  .zone-left,
  .zone-right {
    top: var(--space-2xs);
    bottom: calc(var(--zone-bottom) + var(--space-2xs));
    width: var(--zone-side);
  }

  .zone-left {
    left: var(--space-2xs);
  }

  .zone-right {
    right: var(--space-2xs);
  }

  .zone-bottom {
    right: var(--space-2xs);
    bottom: var(--space-2xs);
    left: var(--space-2xs);
    height: var(--zone-bottom);
  }

  .tray-zone-label {
    color: var(--text-bright);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .tray-zone.hot .tray-zone-label {
    color: var(--primary);
  }
</style>
