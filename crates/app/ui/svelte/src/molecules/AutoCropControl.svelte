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
  import Button from '../atoms/Button.svelte';
  import { manualEdit, photoEdit } from '../lib/store-bridge.js';
  import { cropRectForAspect, levelTransform, resolveCrop } from '../lib/crop-apply.js';
  import { setCropMode } from '../lib/crop-mode.svelte.js';
  import { requestAutoCrop } from '../lib/auto-crop-bridge.js';
  import { autoCropState, resetAutoCropState } from '../lib/auto-crop-state.svelte.js';
  import { frameTransform } from '../lib/film-negative.svelte.js';
  import { t } from '../lib/i18n.js';

  const photoPath = $derived(photoEdit.photoPath ?? null);

  $effect(() => {
    if (autoCropState.photoPath !== photoPath) resetAutoCropState(photoPath);
  });

  // The crop keeps the ratio the photo is framed in: a chosen ratio, else the
  // source's own.
  async function apply(suggestion, leveled) {
    const state = manualEdit.getState();
    const transform = leveled ?? state.adjustments?.transform;
    if (!transform?.crop) return;
    const aspect = transform.crop.aspect_ratio ?? 'Original';
    const rect = cropRectForAspect(suggestion, aspect);
    if (!rect) return;
    const framed = {
      ...transform,
      crop: { ...transform.crop, left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom, aspect_ratio: aspect },
    };
    const crop = await resolveCrop(framed, state);
    manualEdit.setAdjustmentsPath('transform', { ...framed, crop }, { glide: true });
    setCropMode(true);
  }

  async function suggest() {
    const transform = manualEdit.getState().adjustments?.transform;
    if (!photoPath || !transform || autoCropState.pending) return;
    autoCropState.pending = true;
    autoCropState.error = null;
    const requestedPath = photoPath;
    try {
      // On an inverted negative the crop is the picture inside the film border.
      if (manualEdit.getState().adjustments?.film_negative?.enabled) {
        const framed = await frameTransform(manualEdit.getState());
        if (photoPath !== requestedPath) return;
        if (framed) manualEdit.setAdjustmentsPath('transform', framed, { glide: true });
        setCropMode(true);
        return;
      }
      const [suggestion, leveled] = await Promise.all([
        autoCropState.suggestion ?? requestAutoCrop(requestedPath),
        levelTransform(transform).catch(() => null),
      ]);
      if (photoPath !== requestedPath) return;
      autoCropState.suggestion = suggestion;
      await apply(suggestion, leveled);
    } catch (error) {
      if (photoPath === requestedPath) autoCropState.error = String(error);
    } finally {
      if (photoPath === requestedPath) autoCropState.pending = false;
    }
  }
</script>

<div class="auto-crop-control">
  <Button block size="sm" variant="secondary" disabled={!photoPath || autoCropState.pending} onclick={suggest}>
    <svg class="auto-crop-icon" viewBox="0 0 16 16" aria-hidden="true">
      <path d="M2.5 6.5v-4h4M13.5 9.5v4h-4" />
      <path d="M5.5 10.5 10.5 5.5" />
      <circle cx="8" cy="8" r="1.3" fill="currentColor" stroke="none" />
    </svg>
    {autoCropState.pending ? t('manualEdit.geometry.autoCropWorking') : t('manualEdit.geometry.autoCrop')}
  </Button>
  {#if autoCropState.error}
    <p class="auto-crop-error">{autoCropState.error}</p>
  {/if}
</div>

<style>
  .auto-crop-control {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
  }
  .auto-crop-icon {
    width: var(--space-sm);
    height: var(--space-sm);
    color: var(--primary);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: square;
  }
  .auto-crop-error {
    margin: 0;
    color: var(--error);
    font-size: var(--fs-2xs);
  }
</style>
