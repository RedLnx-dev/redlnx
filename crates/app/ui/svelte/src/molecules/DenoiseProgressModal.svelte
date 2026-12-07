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
  import DenoiseAnimation from '../atoms/DenoiseAnimation.svelte';
  import ProgressPhotoList from './ProgressPhotoList.svelte';
  import EditDialog from './EditDialog.svelte';
  import { denoisePrecomputeCancel } from '../lib/jobs-bridge.js';
  import { t } from '../lib/i18n.js';
  import { showToast } from '../../shared/toast.js';
  import { denoiseTimeLabel } from '../lib/denoise-estimate.js';

  let { open = false, progress = null, onbackground } = $props();
  const done = $derived((progress?.done || 0) + (progress?.failed || 0));
  const total = $derived(progress?.total || 0);
  const position = $derived(progress?.currentPath ? Math.min(total, done + 1) : done);
  const percent = $derived(total ? Math.min(100, Math.round(done / total * 100)) : 0);
  const remaining = $derived(Math.max(0, total - done));
  const visiblePhotos = $derived([
    ...(progress?.previousPath ? [{ path: progress.previousPath, position: done, state: 'done' }] : []),
    ...(progress?.currentPath ? [{ path: progress.currentPath, position, state: 'current' }] : []),
    ...(progress?.nextPaths || []).map((path, index) => ({ path, position: position + index + 1, state: 'next' })),
  ].filter((item, index, rows) => rows.findIndex((row) => row.path === item.path) === index));

  async function cancel() {
    try {
      await denoisePrecomputeCancel();
      onbackground?.();
    } catch (error) {
      showToast(String(error), 'error');
    }
  }
</script>

<EditDialog {open} medium title={t('jobs.jobDenoisePrecompute')} onclose={onbackground}>
  <DenoiseAnimation>
    <ProgressPhotoList items={visiblePhotos} />
  </DenoiseAnimation>
  <div class="progress-meta"><p class="count">{t('catalog.transferPhotos', { done: position, total })}</p><p class="eta">{t('manualEdit.denoiseBatch.remaining')}: <strong>{denoiseTimeLabel(remaining, progress?.averageMillisPerPhoto, progress?.measuredPhotos || 0)}</strong></p></div>
  <progress value={percent} max="100" aria-label={t('jobs.jobDenoisePrecompute')}></progress>
  {#snippet footer()}
    {#if total && remaining === 0}
      <Button variant="secondary" onclick={onbackground}>{t('common.close')}</Button>
    {:else}
      <Button variant="ghost" onclick={cancel}>{t('jobs.cancel')}</Button>
      <Button variant="secondary" onclick={onbackground}>{t('catalog.transferBackground')}</Button>
    {/if}
  {/snippet}
</EditDialog>

<style>
  .count,
  .eta {
    margin: 0;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
  }
  .progress-meta {
    display: flex;
    justify-content: space-between;
    gap: var(--space-sm);
  }
  .eta strong { color: var(--text-bright); }
  @media (max-width: 540px) {
    .progress-meta { display: grid; }
  }
  progress {
    width: 100%;
    accent-color: var(--primary);
  }
</style>
