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
  // System status asks for the panel of an import sent to the background; the
  // event is cancelled when there is one to show.
  export const OPEN_IMPORT_PROGRESS_EVENT = 'redlnx:open-import-progress';
</script>

<script>
  import Button from '../atoms/Button.svelte';
  import ModalShell from './ModalShell.svelte';
  import TransferReadout from './TransferReadout.svelte';
  import { t } from '../lib/library-bridge.js';

  // The running import, front and centre until the photographer sends it to
  // the background (the status bar keeps reporting it there).
  let { progress = null, open = false, onbackground, onpause, onresume, onreopen } = $props();

  const SPEED_SMOOTHING = 0.3;
  let speed = $state(0);
  let sample = null;

  const paused = $derived(progress?.phase === 'paused' || progress?.paused === true);

  $effect(() => {
    const reopen = (event) => {
      if (!progress) return;
      event.preventDefault();
      onreopen?.();
    };
    window.addEventListener(OPEN_IMPORT_PROGRESS_EVENT, reopen);
    return () => window.removeEventListener(OPEN_IMPORT_PROGRESS_EVENT, reopen);
  });

  // The job reports bytes per batch: smooth the rate across samples so the
  // readout does not jump with every commit.
  $effect(() => {
    const bytes = progress?.bytesDone ?? 0;
    const now = performance.now();
    if (!progress || paused) {
      sample = null;
      return;
    }
    if (sample?.job !== progress.jobId) {
      sample = null;
      speed = 0;
    }
    if (sample && bytes > sample.bytes && now > sample.at) {
      const rate = ((bytes - sample.bytes) * 1000) / (now - sample.at);
      speed = speed ? speed + (rate - speed) * SPEED_SMOOTHING : rate;
    }
    if (!sample || bytes !== sample.bytes) sample = { job: progress.jobId, bytes, at: now };
  });
</script>

<ModalShell
  {open}
  overlayClass="import-progress-overlay"
  dialogClass="import-progress"
  labelledby="import-progress-title"
  onclose={onbackground}
  closeOnEscape
  usePortal
>
  <header>
    <h2 id="import-progress-title">{t('catalog.transferImportTitle')}</h2>
  </header>

  <div class="body">
    <TransferReadout
      {paused}
      phase={t(`catalog.transferPhase_${progress?.phase || 'queued'}`)}
      count={progress?.total
        ? t('catalog.transferPhotos', {
            done: (progress.done ?? 0) + (progress.skipped ?? 0),
            total: progress.total,
          })
        : ''}
      bytesDone={progress?.bytesDone ?? 0}
      totalBytes={progress?.totalBytes ?? 0}
      bytesPerSecond={speed}
      currentFile={progress?.currentFile ?? ''}
    />
  </div>

  <footer>
    {#if paused}
      <Button variant="ghost" onclick={onresume}>{t('jobs.resume')}</Button>
    {:else}
      <Button variant="ghost" onclick={onpause}>{t('jobs.pause')}</Button>
    {/if}
    <Button variant="secondary" onclick={onbackground}>{t('catalog.transferBackground')}</Button>
  </footer>
</ModalShell>

<style>
  :global(.import-progress-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.import-progress) {
    width: min(calc(var(--space-xl) * 16), calc(100vw - var(--space-xl)));
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
  }

  header,
  footer {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-sm);
  }

  header {
    border-bottom: 1px solid var(--border);
  }

  header h2 {
    margin: 0;
    color: var(--text-bright);
    font-size: var(--fs-md);
  }

  .body {
    padding: var(--space-md) var(--space-sm);
  }

  footer {
    justify-content: flex-end;
    border-top: 1px solid var(--border);
  }
</style>
