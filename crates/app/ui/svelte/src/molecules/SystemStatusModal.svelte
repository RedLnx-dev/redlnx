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
  // Rows the dialog showed last time, across launches: the skeleton holds
  // their height.
  const ROWS_KEY = 'redlnx.systemStatus.rows';
  let lastRowCount = (() => {
    try {
      return Number(localStorage.getItem(ROWS_KEY)) || 4;
    } catch (_) {
      return 4;
    }
  })();
</script>

<script>
  import Button from '../atoms/Button.svelte';
  import Skeleton from '../atoms/Skeleton.svelte';
  import {
    t,
    trainingCancel,
    trainingPause,
    trainingResume,
  } from '../lib/jobs-bridge.js';
  import { buildIngestFunnel } from '../lib/ingest-funnel.js';
  import {
    JOB_DEFS,
    jobsStore,
    loadRecentOps,
    refreshJobs,
    setJobsDetail,
    subscribeRecentOps,
  } from '../lib/jobs-store.svelte.js';
  import { folderMove, folderMoveReadout } from '../lib/library/fileops-move.svelte.js';
  import { OPEN_ENGINE_COMPILE_EVENT, compileModelLabel } from '../lib/engine-compile.js';
  import { formatInstallProgress } from '../lib/settings-bridge.js';
  import { watchSecurityBlocks } from '../lib/system-check.svelte.js';
  import { openLogsFolder } from '../lib/toast-store.svelte.js';
  import EditDialog from './EditDialog.svelte';
  import { OPEN_IMPORT_PROGRESS_EVENT } from './ImportProgressModal.svelte';
  import RecentOperationsList from './RecentOperationsList.svelte';
  import SecurityBlocks from './SecurityBlocks.svelte';
  import StatusRow from './StatusRow.svelte';
  import TransferReadout from './TransferReadout.svelte';

  let { open = false, onclose } = $props();

  let trainingPaused = $state(false);

  // Mounted for the app's life: blocks reported while the dialog is closed
  // still reach the toast and the list.
  $effect(() => {
    void watchSecurityBlocks();
  });

  const moveTitle = $derived(
    folderMove.intent?.kind === 'photos'
      ? 'catalog.movePhotosKicker'
      : folderMove.intent?.moves?.length > 1
        ? 'catalog.moveFoldersKicker'
        : 'catalog.moveFolderKicker',
  );

  const STAGE_ORDER = ['export', 'hot-folder', 'photo-merge', 'geotag', 'catalog-import', 'import', 'fingerprint', 'previews', 'denoise-precompute', 'missing-scan', 'embedding', 'semantic', 'faces-embed'];

  $effect(() => {
    if (!open) return;
    setJobsDetail(true);
    void loadRecentOps(0);
    const unsubscribe = subscribeRecentOps();
    return () => {
      setJobsDetail(false);
      unsubscribe();
    };
  });

  const phases = $derived(
    buildIngestFunnel({
      defs: JOB_DEFS,
      rows: jobsStore.rows,
      policies: jobsStore.policies,
      governor: jobsStore.governor,
      initialized: jobsStore.initialized,
      refreshError: jobsStore.refreshError,
    }),
  );

  function percentOf(progress) {
    const total = Number(progress?.total) || 0;
    if (!total) return null;
    return Math.min(100, Math.round(((Number(progress?.done) || 0) / total) * 100));
  }

  function hasWork(row) {
    return (
      row.running || Number(row.progress?.total) > 0 || Boolean(row.jobError) || Boolean(row.progress?.open) ||
      (row.def.key === 'embedding' && row.indexState && row.indexState !== 'no_vectors')
    );
  }

  // "Needs attention" is left unsaid: it alarms without telling what to do.
  const funnelLabel = (state) => (state === 'attention' ? null : t(`jobs.funnelState.${state}`));

  // An on-request stage with work already done stopped part way: "starts on
  // request" beside a half-full bar would contradict it.
  function waitingLabel(row) {
    if (row.state === 'manual' && Number(row.progress?.done) > 0) return t('jobs.funnelState.manualPartial');
    return funnelLabel(row.state);
  }

  function stateLabel(row) {
    if ((row.def.key === 'export' || row.def.key === 'hot-folder') && !row.running) {
      if (row.progress?.state === 'interrupted') return t('jobs.exportInterrupted');
      if (row.progress?.state === 'paused') return t('jobs.funnelState.user-paused');
    }
    if (row.def.key !== 'embedding') return waitingLabel(row);
    if (row.indexState === 'invalid') return t('jobs.indexInvalid');
    if (row.indexState === 'building' || (row.running && row.last?.phase === 'hnsw'))
      return t('statusbar.indexBuilding');
    if (row.indexState === 'absent' && Number(row.progress?.done) > 0)
      return t('jobs.indexAbsent');
    if (row.indexState === 'ready' && Number(row.progress?.pending) > 0 &&
        (row.state === 'running' || row.state === 'complete'))
      return t('jobs.indexPartial');
    return waitingLabel(row);
  }

  function failedTitle(row) {
    const first = row.reasons[0];
    if (!first) return t('jobs.failedReasonUnavailable', { count: row.progress.failed });
    return t('jobs.failedWithReason', {
      count: row.progress.failed,
      reason: first.reason,
      reasonCount: first.count,
    });
  }

  async function toggle(row) {
    jobsStore.actionError = '';
    try {
      if (row.running) await row.def.pause();
      else await row.def.start();
    } catch (error) {
      jobsStore.actionError = String(error);
    }
    await refreshJobs();
  }

  async function cancelStage(row) {
    jobsStore.actionError = '';
    try {
      await row.def.cancel();
    } catch (error) {
      jobsStore.actionError = String(error);
    }
    await refreshJobs();
  }

  // Actions are named, not drawn: a bare play triangle could mean start, resume
  // or open. A finished stage has nothing left to start.
  function toggleLabel(row) {
    if (row.running) return t('jobs.pause');
    return Number(row.progress?.done) > 0 ? t('jobs.resume') : t('jobs.start');
  }

  function stageActions(row) {
    const stop = { id: row.def.key + ':cancel', label: t('jobs.cancel'), onclick: () => cancelStage(row) };
    if (row.def.cancel && !row.def.start) return row.running ? [stop] : [];
    if (!row.def.start || !row.def.pause || row.state === 'off') return [];
    // A stage that can also stop (the export) is driven only while its run is open.
    if (row.def.cancel && !row.progress?.open) return [];
    const actions = [];
    // Resume only with work left: a stage at 100% whose leftovers failed offers the retry alone.
    const settled = (Number(row.progress?.done) || 0) + (Number(row.progress?.failed) || 0);
    const left = Number(row.progress?.pending) > 0 || settled < (Number(row.progress?.total) || 0);
    if (row.running || (row.state !== 'complete' && left)) {
      actions.push({ id: row.def.key + ':toggle', label: toggleLabel(row), onclick: () => toggle(row) });
    }
    if (row.def.cancel) actions.push(stop);
    return actions;
  }

  // The AI denoise queue has its own progress dialog; a click on the running
  // row brings it back after "continue in background".
  function openDenoise() {
    onclose?.();
    window.dispatchEvent(new CustomEvent('redlnx:open-denoise-progress'));
  }

  // The engine compilation has its own dialog too.
  function openEngineCompile() {
    onclose?.();
    window.dispatchEvent(new CustomEvent(OPEN_ENGINE_COMPILE_EVENT));
  }

  // So has an import sent to the background, while its panel can show it.
  function openImportProgress() {
    const event = new CustomEvent(OPEN_IMPORT_PROGRESS_EVENT, { cancelable: true });
    window.dispatchEvent(event);
    if (event.defaultPrevented) onclose?.();
  }

  const STAGE_PANELS = { 'denoise-precompute': openDenoise, import: openImportProgress };

  async function retryFailed(row) {
    try {
      await row.def.retryFailed();
      await row.def.start();
    } catch (_) {
      void 0;
    }
    refreshJobs();
  }

  async function trainingToggle() {
    try {
      if (trainingPaused) {
        await trainingResume();
        trainingPaused = false;
      } else {
        await trainingPause();
        trainingPaused = true;
      }
    } catch (_) {
      void 0;
    }
  }

  async function trainingStop() {
    try {
      await trainingCancel();
      trainingPaused = false;
    } catch (_) {
      void 0;
    }
  }

  const stageRows = $derived.by(() => {
    const rows = phases.flatMap((phase) => phase.rows).filter(hasWork);
    return STAGE_ORDER.map((key) => rows.find((row) => row.def.key === key)).filter(Boolean);
  });

  $effect(() => {
    if (!jobsStore.detailReady) return;
    lastRowCount = liveRows.length + stageRows.length;
    try {
      localStorage.setItem(ROWS_KEY, String(lastRowCount));
    } catch (_) {
      /* The session still holds the count. */
    }
  });

  const liveRows = $derived.by(() => {
    const rows = [];
    const run = jobsStore.training;
    if (run) {
      const deep = run.phase === 'deep';
      rows.push({
        id: 'training',
        label: t('jobs.jobTraining'),
        state: 'running',
        info: t('jobs.jobTrainingDetail'),
        done: deep ? run.deep_processed : run.processed,
        total: deep ? run.deep_total : run.total,
        percent: Math.min(100, Math.round(run.percentage)),
        failed: Number(run.failed) || 0,
        actions: [
          {
            id: 'training:toggle',
            label: trainingPaused ? t('jobs.resume') : t('jobs.pause'),
            onclick: trainingToggle,
          },
          {
            id: 'training:stop',
            label: t('jobs.cancel'),
            onclick: trainingStop,
          },
        ],
      });
    }
    const download = jobsStore.download;
    if (download) {
      const next = formatInstallProgress(download.progress || {});
      rows.push({
        id: 'download',
        label: t(download.labelKey),
        state: 'running',
        stateLabel: next.text || null,
        percent: next.indeterminate ? null : next.pct,
        failed: 0,
        actions: [],
      });
    }
    const compile = jobsStore.engineCompile;
    if (compile) {
      rows.push({
        id: 'engine-compile',
        label: t('jobs.jobEngineCompile', { engine: compile.engine }),
        state: 'running',
        info: compileModelLabel(compile.consumer),
        done: compile.done,
        total: compile.total,
        percent: compile.total ? Math.round((compile.done / compile.total) * 100) : null,
        failed: 0,
        actions: [],
        onopen: openEngineCompile,
      });
    }
    const batch = jobsStore.processing;
    // The export's own row already shows a run in this process.
    const exporting = jobsStore.rows.some((row) => row.def.key === 'export' && row.progress?.live);
    if (batch && !exporting) {
      rows.push({
        id: 'processing',
        label: t('jobs.jobProcessing'),
        state: 'running',
        done: batch.completed,
        total: batch.total,
        percent: Math.min(100, Math.round(batch.percentage)),
        failed: Number(batch.failed) || 0,
        actions: [],
      });
    }
    return rows;
  });
</script>

<EditDialog {open} title={t('jobs.systemStatus')} anchorTop {onclose}>
  {#if jobsStore.actionError}<p role="alert">{jobsStore.actionError}</p>{/if}
  <div class="groups">
    <SecurityBlocks tr={t} />
    {#if folderMove.moving}
      <section>
        <p class="group">{t(moveTitle)}</p>
        <p class="transfer-target" title={folderMove.intent?.destination}>
          {folderMove.intent?.destination}
        </p>
        <TransferReadout {...folderMoveReadout()} />
      </section>
    {/if}
    {#if !jobsStore.detailReady}
      <ul aria-busy="true">
        {#each { length: lastRowCount } as _, index (index)}
          <li class="row-skeleton" aria-hidden="true">
            <span class="sk-glyph"><Skeleton /></span>
            <span class="sk-name"><Skeleton /></span>
            <span class="sk-bar"><Skeleton /></span>
          </li>
        {/each}
      </ul>
    {:else if liveRows.length || stageRows.length}
      <ul>
        {#each liveRows as row (row.id)}
          <StatusRow
            icon={row.id}
            label={row.label}
            state={row.state}
            stateLabel={row.stateLabel ?? null}
            info={row.info ?? null}
            done={row.done}
            total={row.total}
            percent={row.percent}
            failed={row.failed}
            actions={row.actions}
            onopen={row.onopen ?? null}
          />
        {/each}
        {#each stageRows as row (row.def.key)}
          <StatusRow
            icon={row.def.key}
            label={t(row.def.labelKey)}
            state={row.state}
            stateLabel={stateLabel(row)}
            info={row.jobError || row.progress?.input_dir || (row.def.descriptionKey ? t(row.def.descriptionKey) : null)}
            done={row.progress?.done ?? 0}
            total={row.progress?.total ?? 0}
            percent={percentOf(row.progress)}
            failed={Number(row.progress?.failed) || 0}
            failedTitle={row.progress?.failed > 0 ? failedTitle(row) : null}
            onretry={row.def.retryFailed && !row.running ? () => retryFailed(row) : null}
            actions={stageActions(row)}
            onopen={row.running ? (STAGE_PANELS[row.def.key] ?? null) : null}
          />
        {/each}
      </ul>
    {/if}
    <section class="operations">
      <p class="group">{t('jobs.groupOperations')}</p>
      <RecentOperationsList />
    </section>
  </div>
  {#snippet footer()}
    <Button variant="ghost" size="sm" onclick={openLogsFolder}>{t('common.openLogs')}</Button>
  {/snippet}
</EditDialog>

<style>
  .groups {
    display: grid;
    gap: var(--space-sm);
    padding: var(--space-2xs) 0 var(--space-xs);
  }

  section {
    display: grid;
    gap: var(--space-sm);
  }

  /* The manual-edit effect card: the history sits apart from the live jobs. */
  .operations {
    margin-top: var(--space-xs);
    padding: var(--space-xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
  }

  .operations .group {
    padding-bottom: var(--space-2xs);
    border-bottom: 1px solid var(--border);
  }

  .transfer-target {
    margin: 0;
    overflow: hidden;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.2 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .group {
    margin: 0;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  ul {
    display: grid;
    gap: var(--space-sm);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* StatusRow's box: glyph, name, and the bar under the name. */
  .row-skeleton {
    display: grid;
    grid-template-columns: var(--space-xl) minmax(0, 1fr);
    column-gap: var(--space-sm);
    row-gap: var(--space-xs);
    align-items: center;
  }

  .row-skeleton > span {
    display: block;
    border-radius: var(--radius);
  }

  .sk-glyph {
    height: var(--space-xl);
  }

  .sk-name {
    width: 40%;
    height: var(--space-sm);
  }

  .sk-bar {
    grid-column: 2;
    height: var(--space-2xs);
  }
</style>
