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
  import { basename } from '../../shared/path.js';
  import { untrack } from 'svelte';
  import ExportPhotoPreview from './ExportPhotoPreview.svelte';
  import { t } from '../lib/i18n.js';
  import { denoiseTimeLabel } from '../lib/denoise-estimate.js';

  let { progress = null, pluginProgress = null, paths = [], total = 1, paused = false, cancelling = false } = $props();
  const done = $derived((progress?.completed || 0) + (progress?.failed || 0));
  const targetTotal = $derived(Math.max(1, progress?.total || total));
  const current = $derived(progress?.currentFile || '');
  // The multi export reports a photo by file name, the single export by path.
  const anchor = $derived(current ? paths.findIndex((path) => path === current || basename(path) === current) : -1);

  // The photos spread over the width in two rows of cells: a few just done,
  // the reported one, then what comes next. Workers take photos in order, so
  // the neighbours of the reported photo approximate done and next.
  const CELL_PX = 112;
  const ROWS = 2;
  let stripWidth = $state(0);
  const columns = $derived(Math.max(2, Math.floor(stripWidth / CELL_PX) || 0));
  const cells = $derived.by(() => {
    const count = Math.min(paths.length, columns * ROWS);
    const before = anchor < 0 ? 0 : Math.min(anchor, Math.floor(count / 3));
    const start = Math.max(0, Math.min(anchor < 0 ? 0 : anchor - before, paths.length - count));
    return paths.slice(start, start + count).map((path, offset) => {
      const index = start + offset;
      return {
        key: String(index),
        path,
        position: index + 1,
        state: anchor < 0 ? 'next' : index < anchor ? 'done' : index === anchor ? 'current' : 'next',
      };
    });
  });

  // Wall-clock time per output file over the recent completions, so several
  // workers count as throughput. The first completion also carries the start
  // (models, first decode): it stands alone until a second one replaces it.
  // Time spent paused is not measured.
  const WINDOW = 10;
  let startup = $state(null);
  let intervals = $state([]);
  let measuredFiles = $state(0);
  let last = $state({ at: performance.now(), done: 0 });
  let now = $state(performance.now());
  const averageMillis = $derived.by(() => {
    const items = intervals.length ? intervals : startup ? [startup] : [];
    const files = items.reduce((sum, item) => sum + item.files, 0);
    return files ? items.reduce((sum, item) => sum + item.ms, 0) / files : 0;
  });
  // The time left counts down between completions, never below a second
  // while files remain.
  const remaining = $derived(Math.max(0, targetTotal - done));
  const countdownMillis = $derived(remaining && averageMillis
    ? Math.max(1000, remaining * averageMillis - (now - last.at)) / remaining
    : averageMillis);

  $effect(() => {
    const value = done;
    untrack(() => {
      const at = performance.now();
      const files = value - last.done;
      if (files > 0 && !paused) {
        const item = { ms: at - last.at, files };
        if (startup) intervals = [...intervals.slice(1 - WINDOW), item];
        else startup = item;
        measuredFiles += files;
      }
      last = { at, done: value };
      now = at;
    });
  });
  $effect(() => {
    if (paused) return;
    untrack(() => { last = { ...last, at: performance.now() }; now = last.at; });
    const tick = setInterval(() => { now = performance.now(); }, 1000);
    return () => clearInterval(tick);
  });
</script>

<section class="run-progress" role="status">
  <div class="photo-strip" bind:clientWidth={stripWidth} style:--columns={columns}>
    {#each cells as cell (cell.key)}
      <div class="cell" class:current={cell.state === 'current'} class:completed={cell.state === 'done'} title={cell.path}>
        <span class="thumb"><ExportPhotoPreview photo={cell.path} priority="background" /></span>
        <span class="caption"><b>{cell.position}</b><span class="name">{basename(cell.path)}</span></span>
      </div>
    {/each}
  </div>
  <div class="progress-meta">
    <p class="count">
      {t('workbench.exportFilesProgress', { done, total: targetTotal })}
      {#if progress?.failed}<span class="error">{t('workbench.failed', { count: progress.failed })}</span>{/if}
    </p>
    {#if cancelling || paused}<p class="state">{t(cancelling ? 'workbench.cancelling' : 'workbench.paused')}</p>
    {:else}<p class="eta">{t('manualEdit.denoiseBatch.remaining')}: <strong>{denoiseTimeLabel(remaining, countdownMillis, measuredFiles)}</strong></p>{/if}
  </div>
  {#if progress}<progress max={targetTotal} value={Math.min(done, targetTotal)} aria-label={t('manualEdit.toolbar.exporting')}></progress>
  {:else}<progress aria-label={t('manualEdit.toolbar.exporting')}></progress>{/if}
  {#if pluginProgress}
    <p class="state">{t('plugins.running', { percent: Math.round(pluginProgress.progress * 100) })}</p>
    <progress max="1" value={pluginProgress.progress} aria-label={t('plugins.title')}></progress>
  {/if}
</section>

<style>
  .run-progress { display: grid; gap: var(--space-sm); }
  .photo-strip {
    display: grid;
    grid-template-columns: repeat(var(--columns), minmax(0, 1fr));
    gap: var(--space-xs);
    min-width: 0;
    padding: var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }
  .cell {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    transition: opacity var(--dur-fade) var(--ease-out);
  }
  .thumb {
    display: block;
    aspect-ratio: 3 / 2;
    overflow: hidden;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: var(--bg-input);
  }
  .cell.current { color: var(--text-bright); }
  .cell.current .thumb { border-color: var(--primary); box-shadow: 0 0 0 1px var(--primary); }
  .cell.completed { opacity: 0.45; }
  .caption {
    display: flex;
    gap: var(--space-2xs);
    min-width: 0;
    align-items: baseline;
  }
  .caption b { flex: none; }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count,
  .eta,
  .state {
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
  .state { color: var(--primary); }
  .error { margin-left: var(--space-sm); color: var(--error); }
  progress {
    display: block;
    width: 100%;
    height: var(--space-2xs);
    appearance: none;
    border: 0;
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    overflow: hidden;
  }
  progress::-webkit-progress-bar {
    background: var(--bg-input);
  }
  progress::-webkit-progress-value {
    background: var(--primary);
    transition: width var(--dur-fade) var(--ease-out);
  }
  progress::-moz-progress-bar {
    background: var(--primary);
  }
  @media (max-width: 540px) {
    .progress-meta { display: grid; }
  }
</style>
