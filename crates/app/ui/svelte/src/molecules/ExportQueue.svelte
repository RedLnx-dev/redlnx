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
  import CloseButton from '../atoms/CloseButton.svelte';
  import ExportPhotoPreview from './ExportPhotoPreview.svelte';
  import MotionOverlay from '../motion/MotionOverlay.svelte';
  import { presets } from '../motion/presets.js';
  import { applyPhaseLabel, basename, t } from '../lib/batch-bridge.js';

  // The Export page's queue, on top of its viewport: one row per export in the
  // order they were asked, with its progress while it runs (the style's with the
  // photo it reads). A queued row can be dropped, the running one paused
  // (several files) or cancelled, its style included, a finished
  // one dismissed. While one runs, a transfer scene plays above the rows,
  // picked at random as the folder move and the import do, unless the page
  // shows its own (`scene` false).
  let { jobs = [], scene: withScene = true, onpause, oncancel, ondismiss } = $props();

  const FINISHED = new Set(['done', 'failed', 'cancelled']);
  const SCENES = [presets.xferscene, presets.xferstream, presets.xferteleport];
  const scene = SCENES[Math.floor(Math.random() * SCENES.length)];
  const active = $derived(jobs.find((job) => job.status === 'running' || job.status === 'styling'));

  function status(job) {
    if (job.status === 'queued') return t('post.exportQueued');
    if (job.status === 'styling') {
      const label = applyPhaseLabel(job.phase);
      return job.completed ? `${label} ${job.completed}/${job.total}` : label;
    }
    if (job.status === 'done' && job.applyOnly) return t('post.exportApplied', { count: job.completed, style: job.style.styleName });
    if (job.status === 'running') return `${job.completed}/${job.total}`;
    if (job.status === 'cancelled') return t('workbench.exportCancelled');
    if (job.status === 'failed') return job.error;
    return t('post.exportDialogDone', { count: job.completed, failed: job.failed }) + (job.skipped ? t('post.exportRecapSkipped', { count: job.skipped }) : '');
  }
</script>

<div class="export-queue">
  {#if active && withScene}
    <div class="export-queue-scene">
      <MotionOverlay effect={scene.effectId} settings={scene.settings} paused={active.paused} />
    </div>
  {/if}
  <ol class="export-queue-rows">
    {#each jobs as job (job.id)}
      <li class="export-queue-row" class:failed={job.status === 'failed'}>
        <span class="export-queue-name" title={job.label}>{job.label}</span>
        <span class="export-queue-meta">{t('home.folderPhotos', { count: job.count })}, {job.formats}</span>
        <span class="export-queue-track" class:active={job.status === 'running' || job.status === 'styling'}>
          <i style:width={`${job.total ? Math.min(100, (job.completed / job.total) * 100) : 0}%`}></i>
        </span>
        <span class="export-queue-status" title={job.current || status(job)}>
          {#if job.status === 'styling' && job.current}
            <span class="export-queue-current"><ExportPhotoPreview photo={job.current} label={basename(job.current)} /></span>
          {/if}
          <span>{status(job)}</span>
        </span>
        <span class="export-queue-actions">
          {#if job.status === 'running' && job.multi}
            <Button size="sm" variant="ghost" onclick={() => onpause(job)}>
              {job.paused ? t('post.exportResume') : t('post.exportPause')}
            </Button>
          {/if}
          {#if FINISHED.has(job.status)}
            <CloseButton label={t('common.close')} onclick={() => ondismiss(job)} />
          {:else if job.status === 'queued' || job.status === 'styling' || job.status === 'running'}
            <!-- The writing cannot be cancelled: its photos are undone together. -->
            <Button size="sm" variant="ghost" disabled={job.cancelling || job.phase === 'writing'} onclick={() => oncancel(job)}>{t('common.cancel')}</Button>
          {/if}
        </span>
      </li>
    {/each}
  </ol>
</div>

<style>
  .export-queue {
    display: grid;
    flex: none;
    gap: var(--space-xs);
    padding: var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }

  /* The transfer scenes are drawn for a 21:7.5 box. */
  .export-queue-scene {
    position: relative;
    width: min(100%, 21rem);
    aspect-ratio: 21 / 7.5;
    margin: 0 auto;
  }

  .export-queue-rows {
    display: grid;
    gap: var(--space-3xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* Name, photos and formats, the bar, where it stands, its controls. */
  .export-queue-row {
    display: grid;
    grid-template-columns: minmax(0, 2fr) minmax(0, 1fr) minmax(0, 3fr) minmax(0, 1.5fr) auto;
    align-items: center;
    gap: var(--space-sm);
    min-height: var(--space-xl);
    padding: 0 var(--space-xs);
    font: var(--fs-xs) / 1.2 var(--mono);
  }

  .export-queue-name,
  .export-queue-meta,
  .export-queue-status {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .export-queue-name {
    color: var(--text-bright);
    font-weight: 700;
  }

  .export-queue-meta,
  .export-queue-status {
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  /* The photo the style is reading now. */
  .export-queue-status {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
  }

  .export-queue-status > span:last-child {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .export-queue-current {
    flex: none;
    width: calc(var(--space-xl) * 1.4);
    height: var(--space-xl);
  }

  .failed .export-queue-status {
    color: var(--error);
  }

  .export-queue-track {
    height: var(--space-3xs);
    overflow: hidden;
    border-radius: var(--radius-pill);
    background: var(--border);
  }

  .export-queue-track i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--text-muted);
    transition: width var(--dur-base) linear;
  }

  .export-queue-track.active i {
    background: var(--primary);
  }

  .export-queue-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2xs);
  }
</style>
