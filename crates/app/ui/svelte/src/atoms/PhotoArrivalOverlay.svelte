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
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { motionMs } from '../motion-preference.js';
  import {
    formatCaptureStamp,
    manualEditPhotoInfo,
  } from '../manual-edit-photo-info.js';

  const STORAGE_KEY = 'redlnx.manualEdit.photoArrival.enabled';
  const VISIBLE_MS = 2600;

  let { photo, tone = 'light' } = $props();
  let enabled = $state(loadEnabled());
  let visible = $state(false);
  let leaving = $state(false);
  const arrivalPath = $derived(photo.openingPhotoPath || photo.photoPath);
  const metadataReady = $derived(photo.photoPath === arrivalPath);
  const info = $derived(
    manualEditPhotoInfo(metadataReady ? photo : {}, arrivalPath),
  );
  const stamp = $derived(formatCaptureStamp(info.captured));
  const equipment = $derived([info.camera, info.lens].filter(Boolean).join(', '));
  const announcement = $derived([info.filename, stamp, equipment].filter(Boolean).join('. '));

  function loadEnabled() {
    try {
      return localStorage.getItem(STORAGE_KEY) !== '0';
    } catch (_) {
      return true;
    }
  }

  function persistEnabled() {
    try {
      localStorage.setItem(STORAGE_KEY, enabled ? '1' : '0');
    } catch (_) {
      void 0;
    }
  }

  function toggle() {
    enabled = !enabled;
    persistEnabled();
  }

  $effect(() => {
    const photoPath = arrivalPath;
    if (!enabled || !photoPath) {
      visible = false;
      return;
    }
    visible = true;
    leaving = false;
    // Photo changes are too frequent to animate: the caption appears at once
    // and only fades out.
    const fadeMs = motionMs('--dur-fade');
    const lifetime = metadataReady ? VISIBLE_MS : VISIBLE_MS - fadeMs;
    const fade = window.setTimeout(() => {
      leaving = true;
    }, lifetime - fadeMs);
    const hide = window.setTimeout(() => {
      visible = false;
    }, lifetime);
    return () => {
      window.clearTimeout(fade);
      window.clearTimeout(hide);
    };
  });

  $effect(() => registerShortcutHandler('develop.photoInfo', { run: toggle }));
</script>

{#key arrivalPath}
  {#if visible && info.filename}
    <aside
      class="photo-arrival"
      class:is-dark={tone === 'dark'}
      class:is-leaving={leaving}
      role="status"
      aria-live="polite"
      aria-label={announcement}
    >
      <h2 class="photo-arrival-title">{info.filename}</h2>
      {#if stamp}
        <p class="photo-arrival-detail">{stamp}</p>
      {/if}
      {#if equipment}
        <p class="photo-arrival-detail photo-arrival-equipment">{equipment}</p>
      {/if}
    </aside>
  {/if}
{/key}

<style>
  .photo-arrival {
    --photo-arrival-title-size: clamp(var(--fs-lg), 2vw, calc(var(--fs-xl) * 1.25));
    --photo-arrival-title-tracking: calc(var(--track-snug) * -1);
    --photo-arrival-detail-color: var(--text);

    position: absolute;
    z-index: 6;
    top: clamp(var(--space-md), 5vh, calc(var(--space-xl) * 1.5));
    left: clamp(var(--space-md), 3vw, var(--space-xl));
    width: calc(100% - var(--space-xl));
    max-width: calc(var(--space-xl) * 16);
    color: var(--text-bright);
    text-shadow: 0 1px 4px var(--panel-scrim);
    pointer-events: none;
    transition: opacity var(--dur-fade) var(--ease-out);
  }

  .photo-arrival.is-leaving {
    opacity: 0;
  }

  .photo-arrival.is-dark {
    --photo-arrival-detail-color: var(--text-muted);

    color: var(--viewer-bg-black);
    text-shadow: 0 1px 4px var(--surface-glint-strong);
  }

  .photo-arrival-title {
    overflow: hidden;
    color: inherit;
    font-family: var(--sans);
    font-size: var(--photo-arrival-title-size);
    font-weight: 600;
    font-kerning: normal;
    line-height: 0.95;
    letter-spacing: var(--photo-arrival-title-tracking);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .photo-arrival-detail {
    overflow: hidden;
    margin-top: var(--space-sm);
    opacity: 0.9;
    color: var(--photo-arrival-detail-color);
    font: 600 var(--fs-lg) / 1.12 var(--sans);
    letter-spacing: var(--track-tight);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .photo-arrival-equipment {
    margin-top: var(--space-2xs);
    font-size: var(--fs-sm);
    letter-spacing: var(--track-snug);
  }
</style>
