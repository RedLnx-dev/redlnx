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
  import Skeleton from '../atoms/Skeleton.svelte';
  import Modal from './Modal.svelte';
  import UndoOutcome from './UndoOutcome.svelte';
  import { ICONS } from '../../icons.js';
  import { t } from '../lib/jobs-bridge.js';
  import { loadRecentOps, recentOps, runOperationAction } from '../lib/jobs-store.svelte.js';

  const OP_LABEL = {
    move: 'jobs.opMove',
    rename: 'jobs.opRename',
    trash: 'jobs.opTrash',
    deletePermanently: 'jobs.opDeletePermanently',
    restore: 'jobs.opRestore',
    removeFromCatalog: 'jobs.opRemoveFromCatalog',
    relocate: 'jobs.opRelocate',
    batchApply: 'jobs.opBatchApply',
    gpxGeotag: 'jobs.opGpxGeotag',
    lrcatSync: 'jobs.opLrcatSync',
    trainClear: 'jobs.opTrainClear',
  };

  const ACTION_LABEL = {
    undo: 'jobs.opsUndo',
    resume: 'jobs.opsResume',
    restoreFolder: 'jobs.opsRestoreFolder',
  };
  const OP_ICON = { move: 'folder', rename: 'edit', trash: 'trash', deletePermanently: 'error', restore: 'refresh', removeFromCatalog: 'library', relocate: 'folderOpen', batchApply: 'sliders', gpxGeotag: 'tag', lrcatSync: 'library', trainClear: 'learn' };

  let pending = $state(null);
  let openId = $state(null);

  function actionLabel(operation) {
    return t(ACTION_LABEL[operation.capability]);
  }

  function act(operation) {
    if (operation.confirm) pending = operation;
    else void runOperationAction(operation);
  }

  async function confirm() {
    const operation = pending;
    pending = null;
    await runOperationAction(operation);
  }
</script>

<div class="ops">
  {#if recentOps.error}
    <p class="error">{recentOps.error}</p>
  {/if}
  {#if recentOps.lastUndo}
    <UndoOutcome report={recentOps.lastUndo} {t} />
  {/if}
  {#if !recentOps.items.length && recentOps.loading}
    <ul aria-busy="true">
      {#each { length: recentOps.limit } as _, index (index)}
        <li class="op-skeleton" aria-hidden="true">
          <span class="sk-icon"><Skeleton /></span>
          <span class="sk-lines"><span><Skeleton /></span><span><Skeleton /></span></span>
          <span class="sk-act"><Skeleton /></span>
        </li>
      {/each}
    </ul>
  {:else if !recentOps.items.length}
    <p class="empty">{t('jobs.opsEmpty')}</p>
  {:else}
    <ul>
      {#each recentOps.items as operation (operation.id)}
        <li>
          <span class="op-icon" aria-hidden="true">{@html ICONS[OP_ICON[operation.op] || 'folder'](16)}</span>
          <div class="what">
            <div class="head">
              <span class="op">{t(OP_LABEL[operation.op] || OP_LABEL.move)}</span>
              <span class="target" title={operation.target}>{operation.target}</span>
            </div>
            <div class="sub">
              <span class="meta" class:failed={operation.failed > 0}>
                {t(operation.kind === 'trainClear' ? 'jobs.opsSources' : 'jobs.opsCount', { count: operation.photos })}, {new Date(operation.ts).toLocaleDateString()}
              </span>
              <button
                class="toggle"
                type="button"
                aria-expanded={openId === operation.id}
                onclick={() => (openId = openId === operation.id ? null : operation.id)}
              >{@html openId === operation.id ? ICONS.chevronDown(10) : ICONS.chevronRight(10)}{t('workbench.details')}</button>
            </div>
          </div>
          {#if ACTION_LABEL[operation.capability]}
            <span class="act">
              <Button variant="secondary" size="sm" disabled={recentOps.loading || recentOps.acting} onclick={() => act(operation)}>{actionLabel(operation)}</Button>
            </span>
          {/if}
          {#if openId === operation.id}
            <div class="detail">
              <p>{operation.target}<br />{new Date(operation.ts).toLocaleString()}, {operation.status}</p>
              {#if operation.failed && operation.kind !== 'batch'}<p class="error">{t('workbench.failed', { count: operation.failed })}</p>{/if}
              {#if operation.status === 'partially-rolled-back'}
                <p class="error">{t('jobs.opsBatchPartial', { count: operation.failed })}</p>
              {/if}
              {#if operation.failedPhotos?.length}
                <ul class="failures">
                  {#each operation.failedPhotos as photo}
                    <li>{photo.path}: {photo.error}</li>
                  {/each}
                </ul>
              {/if}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    {#if recentOps.total > recentOps.limit}
      <nav aria-label={t('jobs.groupOperations')}>
        <Button variant="ghost" size="sm" disabled={recentOps.loading || recentOps.acting || recentOps.offset === 0} onclick={() => loadRecentOps(recentOps.offset - recentOps.limit)}>{t('workbench.previous')}</Button>
        <span>{t('workbench.page', { page: Math.floor(recentOps.offset / recentOps.limit) + 1, pages: Math.ceil(recentOps.total / recentOps.limit) })}</span>
        <Button variant="ghost" size="sm" disabled={recentOps.loading || recentOps.acting || recentOps.offset + recentOps.limit >= recentOps.total} onclick={() => loadRecentOps(recentOps.offset + recentOps.limit)}>{t('workbench.next')}</Button>
      </nav>
    {/if}
  {/if}
</div>

<Modal
  open={!!pending}
  variant="squircle"
  tone="primary"
  kicker={pending ? t(OP_LABEL[pending.op] || OP_LABEL.move) : ''}
  title={pending ? t('jobs.opsConfirmTitle', { action: actionLabel(pending) }) : ''}
  message={pending
    ? t('jobs.opsConfirmBody', { target: pending.target, count: pending.photos }) +
      (pending.crossedVolume ? ' ' + t('jobs.opsConfirmCrossed') : '')
    : ''}
  confirmLabel={pending ? actionLabel(pending) : ''}
  cancelLabel={t('jobs.opsConfirmKeep')}
  onconfirm={confirm}
  oncancel={() => (pending = null)}
/>

<style>
  .ops {
    display: grid;
    gap: var(--space-sm);
    justify-items: start;
  }
  .op-icon { display: grid; grid-row: 1 / span 2; color: var(--text-muted); }
  nav { display: flex; align-items: center; justify-content: space-between; width: 100%; font-size: var(--fs-2xs); }
  .toggle {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: 0;
    color: var(--text-muted);
    background: none;
    border: 0;
    font: var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-tight);
    text-transform: none;
    cursor: pointer;
  }
  .toggle :global(svg) { flex: none; width: var(--space-xs); height: var(--space-xs); }
  .toggle:hover,
  .toggle:focus-visible { color: var(--text); }
  .act { grid-column: 3; grid-row: 1 / span 2; }
  .detail { grid-column: 2 / -1; color: var(--text-muted); font-size: var(--fs-2xs); }
  .detail p { margin: var(--space-3xs) 0; overflow-wrap: anywhere; }
  .failures { padding-left: var(--space-sm); overflow-wrap: anywhere; color: var(--error); }

  ul {
    display: grid;
    width: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* The detail opens in its own row, so icon, text and action never move. */
  .ops > ul > li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    column-gap: var(--space-sm);
    padding: var(--space-2xs) 0;
    border-bottom: 1px solid var(--border);
  }

  .sk-icon,
  .sk-act,
  .sk-lines > span {
    display: block;
    border-radius: var(--radius);
  }
  .sk-icon { width: var(--space-md); height: var(--space-md); }
  .sk-lines { display: grid; gap: var(--space-xs); }
  .sk-lines > span { width: 45%; height: var(--space-sm); }
  .sk-lines > span + span { width: 30%; }
  .sk-act { width: 4.5rem; height: var(--space-xl); }

  .what {
    display: grid;
    grid-row: 1 / span 2;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .head,
  .sub {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    min-width: 0;
  }


  .op {
    flex: none;
    color: var(--text-bright);
    font: 700 var(--fs-2xs) / 1.4 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }

  .target {
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    font-family: var(--mono);
    font-size: var(--fs-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .meta.failed {
    color: var(--danger);
  }

  .empty,
  .error {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .error {
    color: var(--danger);
  }
</style>
