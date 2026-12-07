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
  import MotionOverlay from '../motion/MotionOverlay.svelte';
  import { presets } from '../motion/presets.js';
  import { formatBytes } from '../lib/format-bytes.js';
  import { t } from '../lib/library-bridge.js';

  // What a running transfer shows, shared by the folder move and the import:
  // the scene, the phase, counts, throughput, time left and the file in hand.
  let {
    phase = '',
    count = '',
    bytesDone = 0,
    totalBytes = 0,
    bytesPerSecond = 0,
    currentFile = '',
    paused = false,
  } = $props();

  // Each transfer draws one of the three transfer scenes, picked at random.
  const scenes = [presets.xferscene, presets.xferstream, presets.xferteleport];
  const scene = scenes[Math.floor(Math.random() * scenes.length)];

  const percent = $derived(totalBytes > 0 ? Math.min(100, (bytesDone / totalBytes) * 100) : 0);
  const secondsLeft = $derived(
    bytesPerSecond > 0 && totalBytes > bytesDone ? (totalBytes - bytesDone) / bytesPerSecond : 0,
  );
  const fileName = $derived(String(currentFile || '').split(/[\\/]/).filter(Boolean).at(-1) ?? '');

  function formatTime(seconds) {
    const whole = Math.max(1, Math.round(seconds));
    const minutes = Math.floor(whole / 60);
    const rest = String(whole % 60).padStart(2, '0');
    return minutes > 0 ? `${minutes}m ${rest}s` : `${whole}s`;
  }
</script>

<div class="readout">
  <div class="readout-scene">
    <MotionOverlay effect={scene.effectId} settings={scene.settings} {paused} />
  </div>

  <div class="readout-head">
    <strong>{phase}</strong>
    {#if count}<span>{count}</span>{/if}
  </div>

  <div
    class="readout-track"
    class:indeterminate={!totalBytes}
    role="progressbar"
    aria-label={phase}
    aria-valuenow={Math.round(percent)}
  >
    <i style:width={totalBytes ? `${percent}%` : null}></i>
  </div>

  <div class="readout-meta">
    <span>{formatBytes(bytesDone)}{#if totalBytes} / {formatBytes(totalBytes)}{/if}</span>
    {#if !paused && bytesPerSecond > 0}
      <span>{formatBytes(bytesPerSecond)}/s</span>
      {#if secondsLeft > 0}
        <span>{t('catalog.transferRemaining', { time: formatTime(secondsLeft) })}</span>
      {/if}
    {/if}
  </div>

  {#if fileName && !paused}
    <span class="readout-file" title={currentFile}>{fileName}</span>
  {/if}
</div>

<style>
  .readout {
    display: grid;
    gap: var(--space-xs);
    min-width: 0;
  }

  /* The transfer scenes are drawn for a 21:7.5 box. */
  .readout-scene {
    position: relative;
    width: min(100%, 21rem);
    aspect-ratio: 21 / 7.5;
    margin: 0 auto;
  }

  .readout-head,
  .readout-meta {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-sm);
    min-width: 0;
  }

  .readout-head strong {
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.2 var(--mono);
  }

  .readout-head span,
  .readout-meta {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .readout-meta span:first-child {
    color: var(--text);
  }

  .readout-track {
    height: var(--space-3xs);
    overflow: hidden;
    border-radius: var(--radius-pill);
    background: var(--border);
  }

  .readout-track i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--primary);
    transition: width var(--dur-base) linear;
  }

  .readout-track.indeterminate i {
    width: 38%;
    animation: readout-sweep 1.1s var(--ease-out) var(--loop);
  }

  .readout-file {
    overflow: hidden;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.2 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @keyframes readout-sweep {
    from {
      transform: translateX(-105%);
    }
    to {
      transform: translateX(280%);
    }
  }
</style>
