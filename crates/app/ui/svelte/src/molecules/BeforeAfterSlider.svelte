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
  import Spinner from '../atoms/Spinner.svelte';
  import { t } from '../lib/i18n.js';

  let { src = null, afterSrc = null, pending = false, label, contain = false, beforeLabel, afterLabel = 'RedLnx' } = $props();

  let position = $state(50);
  let track = $state(null);
  let dragging = $state(false);

  function setFromClientX(clientX) {
    if (!track) return;
    const rect = track.getBoundingClientRect();
    if (rect.width <= 0) return;
    const pct = ((clientX - rect.left) / rect.width) * 100;
    position = Math.min(100, Math.max(0, pct));
  }

  function onpointerdown(event) {
    dragging = true;
    track?.setPointerCapture?.(event.pointerId);
    setFromClientX(event.clientX);
  }
  function onpointermove(event) {
    if (dragging) setFromClientX(event.clientX);
  }
  function onpointerup(event) {
    dragging = false;
    track?.releasePointerCapture?.(event.pointerId);
  }
  function onkeydown(event) {
    if (event.key === 'ArrowLeft') position = Math.max(0, position - 4);
    else if (event.key === 'ArrowRight') position = Math.min(100, position + 4);
    else if (event.key === 'Home') position = 0;
    else if (event.key === 'End') position = 100;
    else return;
    event.preventDefault();
  }
</script>

<div
  class="ba-track"
  class:dragging
  class:contain
  bind:this={track}
  role="slider"
  tabindex="0"
  aria-label={label ?? t('post.batchCompareAria')}
  aria-valuemin="0"
  aria-valuemax="100"
  aria-valuenow={Math.round(position)}
  {onpointerdown}
  {onpointermove}
  {onpointerup}
  onpointercancel={onpointerup}
  {onkeydown}
>
  {#if src}
    <img class="ba-img before" {src} alt="Original" draggable="false" />
    <div class="ba-after" style="clip-path: inset(0 0 0 {position}%)">
      <img class="ba-img after" src={afterSrc || src} alt="Styled preview" draggable="false" />
    </div>
    {#if pending}
      <span class="ba-pending" aria-hidden="true"><Spinner size="var(--space-sm)" /></span>
    {/if}
    <span class="ba-tag left">{beforeLabel ?? t('manualEdit.chrome.compareFull')}</span>
    <span class="ba-tag right">{afterLabel}</span>
    <div class="ba-handle" style="left:{position}%">
      <span class="ba-grip" aria-hidden="true"></span>
    </div>
  {:else}
    <div class="ba-empty">{t('post.batchCompareEmpty')}</div>
  {/if}
</div>

<style>
  .ba-track {
    position: relative;
    width: 100%;
    aspect-ratio: 3 / 2;
    overflow: hidden;
    background: var(--media-bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    touch-action: none;
    cursor: ew-resize;
    user-select: none;
  }
  .ba-img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    pointer-events: none;
  }
  .ba-after {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }
  .contain .ba-img { object-fit: contain; }
  .ba-pending {
    position: absolute;
    right: var(--space-sm);
    bottom: var(--space-sm);
    display: flex;
    pointer-events: none;
  }
  .ba-tag {
    position: absolute;
    top: var(--space-2xs);
    padding: var(--space-3xs) var(--space-2xs);
    background: var(--modal-scrim);
    color: var(--text-bright);
    font-size: var(--fs-2xs);
    font-weight: 700;
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    pointer-events: none;
  }
  .ba-tag.left {
    left: var(--space-2xs);
  }
  .ba-tag.right {
    right: var(--space-2xs);
    color: var(--primary);
  }
  .ba-handle {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    background: var(--primary);
    transform: translateX(-1px);
    pointer-events: none;
  }
  .ba-grip {
    position: absolute;
    top: 50%;
    left: 50%;
    width: 1.7rem;
    height: 1.7rem;
    transform: translate(-50%, -50%);
    background: var(--bg-elevated);
    border: 2px solid var(--primary);
    border-radius: 50%;
    cursor: ew-resize;
  }
  .ba-track:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  .ba-empty {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
</style>
