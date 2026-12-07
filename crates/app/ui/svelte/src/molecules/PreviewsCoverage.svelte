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
  import CatalogStatusRow from './CatalogStatusRow.svelte';
  import {
    t,
    libraryPreviewsStart,
    libraryPreviewsPause,
    libraryPreviewsProgress,
    onPreviewsProgress,
  } from '../lib/library-bridge.js';

  let { scope = null, variant = 'inline' } = $props();

  let running = $state(false);
  let snapshot = $state(null);
  let progress = $state(null);
  let error = $state('');

  async function refresh() {
    try {
      const status = await libraryPreviewsProgress(scope);
      running = status.running;
      progress = status.progress;
      if (status.running && status.last) snapshot = status.last;
    } catch {
      progress = null;
    }
  }

  $effect(() => {
    void scope;
    let unlisten;
    onPreviewsProgress((payload) => {
      if (payload?.phase === 'error') {
        error = String(payload.message || 'previews failed');
        running = false;
        return;
      }
      snapshot = payload;
      running = payload.phase === 'previews';
      if (progress) progress = { ...progress, done: payload.done, failed: payload.failed };
    }).then((fn) => {
      unlisten = fn;
    });
    refresh();
    return () => unlisten?.();
  });

  async function start() {
    error = '';
    try {
      await libraryPreviewsStart(scope);
      running = true;
    } catch (failure) {
      error = String(failure);
      running = false;
    }
  }

  async function pause() {
    try {
      await libraryPreviewsPause();
    } catch (failure) {
      error = String(failure);
    }
  }

  function incomplete() {
    return progress && progress.total > 0 && progress.done + progress.failed < progress.total;
  }

  function formatEta(seconds) {
    const whole = Math.max(0, Math.round(seconds));
    if (whole >= 3600) return `${Math.floor(whole / 3600)}h ${Math.floor((whole % 3600) / 60)}m`;
    if (whole >= 60) return `${Math.floor(whole / 60)}m`;
    return `${whole}s`;
  }

  function progressLabel(current) {
    return t('catalog.previewsRunning', {
      done: current.done,
      total: current.total,
      rate: (current.img_per_s ?? 0).toFixed(1),
      eta: formatEta(current.eta_s ?? 0),
    });
  }
</script>

{#if variant === 'row'}
  {#if progress?.total > 0}
    <CatalogStatusRow
      label={t('catalog.statusPreviews')}
      value={t('catalog.statusOf', {
        done: (progress.done ?? 0).toLocaleString(),
        total: progress.total.toLocaleString(),
      })}
      percent={running || incomplete() ? ((progress.done ?? 0) / progress.total) * 100 : null}
      detail={running && snapshot ? progressLabel(snapshot) : ''}
      error={error ? t('catalog.previewsFailed', { error }) : ''}
      actions={running
        ? [{ label: t('catalog.statusPause'), onclick: pause }]
        : incomplete()
          ? [{ label: progress.done > 0 ? t('catalog.statusResume') : t('catalog.statusStart'), onclick: start }]
          : []}
    />
  {/if}
{:else if error}
  <span class="lib-previews-error">{t('catalog.previewsFailed', { error })}</span>
{:else if running && snapshot}
  <span class="lib-previews-progress">{progressLabel(snapshot)}</span>
  <Button variant="secondary" size="sm" onclick={pause}>{t('catalog.previewsPause')}</Button>
{:else if incomplete()}
  <Button variant="secondary" size="sm" onclick={start}>
    {progress.done > 0 ? t('catalog.previewsResume') : t('catalog.previewsAction')}
  </Button>
{/if}

<style>
  .lib-previews-progress {
    color: var(--text-muted);
    font: 600 var(--fs-xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }

  .lib-previews-error {
    color: var(--error);
    font-size: var(--fs-xs);
  }
</style>
