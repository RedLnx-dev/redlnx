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
  import { parentDir } from '../../shared/path.js';
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import FolderIcon from '../atoms/FolderIcon.svelte';
  import ModalShell from './ModalShell.svelte';
  import TransferReadout from './TransferReadout.svelte';
  import { t } from '../lib/library-bridge.js';
  import { formatBytes } from '../lib/format-bytes.js';
  import {
    cancelFolderMove,
    chooseMoveDestination,
    confirmFolderMove,
    folderMove,
    folderMoveReadout,
  } from '../lib/library/fileops-move.svelte.js';

  const REFUSAL_KEYS = {
    sourceOutsideRoots: 'fileopsRefusalSourceOutsideRoots',
    destinationOutsideRoots: 'fileopsRefusalDestinationOutsideRoots',
    sourceIsSymlink: 'fileopsRefusalSourceIsSymlink',
    sourceMissing: 'fileopsRefusalSourceMissing',
    alreadyAtDestination: 'fileopsRefusalAlreadyAtDestination',
    targetOccupied: 'fileopsRefusalTargetOccupied',
    pairPartnerRefused: 'fileopsRefusalPairPartner',
  };

  // A move sent to the background closes; System status shows it until it ends.
  let background = $state(false);
  $effect(() => {
    if (!folderMove.moving) background = false;
  });
  const open = $derived(Boolean(folderMove.intent) && !(folderMove.moving && background));
  const intent = $derived(folderMove.intent);
  const plan = $derived(folderMove.plan);
  const route = $derived(folderMove.route);
  const sourcePaths = $derived.by(() => {
    if (!intent) return [];
    if (intent.kind === 'folder') return intent.moves.map((move) => move.from);
    const planned = [...new Set((plan?.photos || []).map((photo) => parentDir(photo.source)))];
    return planned.length || !intent.source ? planned : [parentDir(intent.source)];
  });
  const sourceLabel = $derived(
    sourcePaths.length > 1
      ? t('catalog.moveFoldersCount', { count: sourcePaths.length })
      : baseNameOf(sourcePaths[0] || intent?.from || ''),
  );
  const sourcePath = $derived(
    sourcePaths.length > 1 ? `${sourcePaths[0]} +${sourcePaths.length - 1}` : sourcePaths[0] || '',
  );
  const targetLabel = $derived(baseNameOf(intent?.destination || ''));
  const photoCount = $derived(
    intent?.kind === 'folder'
      ? (plan?.totals.photos ?? intent.nodes.reduce((total, node) => total + node.count, 0))
      : (plan?.totals.photos ?? intent?.assetIds?.length ?? 0),
  );
  const canConfirm = $derived(
    !folderMove.planning &&
      !folderMove.moving &&
      !folderMove.error &&
      ['folders', 'assets'].includes(route) &&
      (route === 'folders' || (plan?.photos?.length ?? 0) > 0),
  );
  const gateMessage = $derived(
    route === 'gate-empty' ? t('catalog.moveFolderNothing') : '',
  );

  function baseNameOf(path) {
    return String(path || '').split(/[\\/]/).filter(Boolean).at(-1) ?? '';
  }

  function refusalText(refusal) {
    if (refusal?.reason === 'notEnoughSpace') {
      return t('catalog.fileopsRefusalNotEnoughSpace', {
        needed: formatBytes(refusal.neededBytes),
        available: formatBytes(refusal.availableBytes),
      });
    }
    const key = REFUSAL_KEYS[refusal?.reason];
    return key ? t(`catalog.${key}`) : refusal?.reason || '';
  }
</script>

<ModalShell
  {open}
  overlayClass="library-move-folder-overlay"
  dialogClass="library-move-folder"
  labelledby="library-move-folder-title"
  onclose={folderMove.moving ? () => (background = true) : cancelFolderMove}
  closeOnBackdrop={!folderMove.moving}
  closeOnEscape
  usePortal
>
  <!-- While the transfer runs the route below says what moves where: the title
       would only repeat it. -->
  {#if !folderMove.moving}
    <header>
      <h2 id="library-move-folder-title">
        {t(
          intent?.kind === 'photos'
            ? 'catalog.movePhotosKicker'
            : intent?.moves?.length > 1
              ? 'catalog.moveFoldersKicker'
              : 'catalog.moveFolderKicker',
        )}
      </h2>
      <CloseButton label={t('common.close')} onclick={cancelFolderMove} />
    </header>
  {/if}

  <div class="body" aria-busy={folderMove.planning || folderMove.moving}>
    {#if folderMove.moving}
      <p class="transfer-route" id="library-move-folder-title">
        <span title={sourcePath}>{sourceLabel}</span>
        <svg viewBox="0 0 36 16" width="24" height="12" aria-hidden="true">
          <path d="M2 8h29M25 2l6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.5" />
        </svg>
        <strong title={intent?.destination}>{targetLabel}</strong>
      </p>
      <TransferReadout {...folderMoveReadout()} />
    {:else}
    <div class="route">
      <div class="endpoint">
        <div class="folder-glyph"><FolderIcon size={44} /></div>
        <strong>{sourceLabel}</strong>
        <span title={sourcePath}>{sourcePath}</span>
      </div>
      <div class="direction-wrap">
        <svg class="direction" viewBox="0 0 36 16" width="36" height="16" aria-hidden="true">
          <path d="M2 8h29M25 2l6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.5" />
        </svg>
      </div>
      <div class="endpoint target">
        <div class="folder-glyph"><FolderIcon size={44} /></div>
        <strong>{targetLabel}</strong>
        <span title={intent?.destination}>{intent?.destination}</span>
      </div>
    </div>

    <div class="totals">
      <strong>{t('catalog.photoCount', { count: photoCount })}</strong>
      <span></span>
      <strong>{formatBytes(plan?.totals.bytesToMove ?? 0)}</strong>
    </div>
    {/if}

    {#if gateMessage}<p class="notice">{gateMessage}</p>{/if}
    {#if plan?.refusals?.length}
      <p class="notice">
        {t('catalog.moveFolderRefusals', { count: plan.refusals.length })}
        <span>{refusalText(plan.refusals[0])}</span>
      </p>
    {/if}
    {#if folderMove.error}<p class="error">{folderMove.error}</p>{/if}
  </div>

  {#if folderMove.moving}
    <footer>
      <Button variant="ghost" onclick={() => (background = true)}>{t('catalog.transferBackground')}</Button>
    </footer>
  {:else}
  <footer>
    {#if folderMove.error}
      <Button variant="ghost" onclick={chooseMoveDestination}>{t('catalog.moveChooseDestination')}</Button>
    {/if}
    <Button variant="ghost" disabled={folderMove.moving} onclick={cancelFolderMove}>
      {t('common.cancel')}
    </Button>
    <Button variant="primary" disabled={!canConfirm} onclick={confirmFolderMove}>
      {t('catalog.moveFolderStart')}
    </Button>
  </footer>
  {/if}
</ModalShell>

<style>
  .transfer-route {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-xs);
    min-width: 0;
    color: var(--text-muted);
    font: 600 var(--fs-xs) / 1.2 var(--mono);
  }

  .transfer-route span,
  .transfer-route strong {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .transfer-route strong {
    color: var(--primary);
  }

  :global(.library-move-folder-overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }

  :global(.library-move-folder) {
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
    justify-content: space-between;
    gap: var(--space-sm);
    padding: var(--space-sm);
  }

  header {
    border-bottom: 1px solid var(--border);
  }

  header h2,
  .body p {
    margin: 0;
  }

  header h2 {
    color: var(--text-bright);
    font-size: var(--fs-md);
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    padding: var(--space-md) var(--space-sm);
  }

  .route {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: var(--space-sm);
  }

  .endpoint {
    display: grid;
    min-width: 0;
    place-items: center;
    gap: var(--space-3xs);
    padding: var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-subtle);
    text-align: center;
  }

  .endpoint.target {
    border-color: var(--primary-border);
    background: var(--primary-bg);
  }

  .folder-glyph {
    color: var(--text-muted);
  }

  .target .folder-glyph {
    color: var(--primary);
  }

  .endpoint strong,
  .endpoint span {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .endpoint strong {
    color: var(--text-bright);
    font-size: var(--fs-sm);
  }

  .endpoint span {
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.2 var(--mono);
  }

  .direction {
    color: var(--text-muted);
  }

  .direction-wrap {
    position: relative;
    display: grid;
    width: 48px;
    height: 42px;
    place-items: center;
  }

  .totals {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-xs);
    color: var(--text);
    font: 650 var(--fs-sm) / 1 var(--mono);
  }

  .totals span {
    width: var(--space-3xs);
    height: var(--space-3xs);
    border-radius: var(--radius-pill);
    background: var(--text-muted);
  }

  .notice,
  .error {
    padding: var(--space-2xs) var(--space-xs);
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
    color: var(--warning);
    font-size: var(--fs-xs);
  }

  .notice span {
    margin-left: var(--space-2xs);
    color: var(--text-muted);
  }

  .error {
    color: var(--error);
  }

  footer {
    justify-content: flex-end;
    border-top: 1px solid var(--border);
  }

  @media (max-width: 520px) {
    .route {
      gap: var(--space-2xs);
    }

    .endpoint {
      padding: var(--space-xs);
    }

    .direction {
      width: var(--space-lg);
    }
  }
</style>
