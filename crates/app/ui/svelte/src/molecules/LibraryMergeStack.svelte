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
  import Button from '../atoms/Button.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import ModalShell from './ModalShell.svelte';
  import { t } from '../lib/library-bridge.js';
  import { assetThumbnailUrl, requestAssetThumbnails } from '../lib/library/asset-thumbs.svelte.js';
  import { isPairRole, setMergeStacked, stackTitleKey } from '../lib/library/photo-merge.js';
  import { showToast } from '../../shared/toast.js';

  // `items` is the stack's top followed by the rest, a merge's in merge order.
  // `onstacked(stacked)` lets the view put the rest back or take it out.
  let { items = [], kind = 'hdr', stacked = true, onclose, onopen, onstacked } = $props();
  $effect(() => { if (items.length) void requestAssetThumbnails(items); });
  const filename = (asset) => basename(asset.path);
  const result = $derived(items[0] ?? null);
  const sources = $derived(items.slice(1));
  let busy = $state(false);

  async function toggleStacked() {
    if (busy || !result) return;
    busy = true;
    try {
      await setMergeStacked(result.asset_id, !stacked);
      onstacked?.(!stacked);
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      busy = false;
    }
  }
</script>

<ModalShell
  open={items.length > 0}
  overlayClass="merge-stack-overlay"
  dialogClass="merge-stack"
  label={t(stackTitleKey(kind))}
  usePortal
  {onclose}
>
  {#if result}
    <header class="stack-head">
      <span class="stack-kicker"><i></i>{t(stackTitleKey(kind))}</span>
      <span class="stack-file" title={result.path}>{filename(result)}</span>
      <Button variant="ghost" size="sm" disabled={busy} onclick={toggleStacked}>
        {t(stacked ? (isPairRole(kind) ? 'catalog.pairSeparate' : 'catalog.mergeUnstack') : 'catalog.mergeRestack')}
      </Button>
      <CloseButton label={t('common.close')} onclick={onclose} />
    </header>
    <button class="stack-tile is-result" type="button" aria-label={filename(result)} onclick={() => onopen(result)}>
      <span class="stack-thumb">
        {#if assetThumbnailUrl(result)}<img src={assetThumbnailUrl(result)} alt="" />{/if}
      </span>
    </button>
    <div class="stack-sources">
      {#each sources as asset, index (asset.asset_id)}
        <button class="stack-tile" type="button" onclick={() => onopen(asset)}>
          <span class="stack-thumb">
            {#if assetThumbnailUrl(asset)}<img src={assetThumbnailUrl(asset)} alt="" />{/if}
          </span>
          <span class="stack-caption">
            <span class="stack-index">{String(index + 1).padStart(2, '0')}</span>
            <span class="stack-name">{filename(asset)}</span>
          </span>
        </button>
      {/each}
    </div>
  {/if}
</ModalShell>

<style>
  :global(.merge-stack-overlay) {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 2);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }
  :global(.merge-stack) {
    display: grid;
    gap: var(--space-sm);
    width: min(56rem, 100%);
    max-height: 90vh;
    overflow: auto;
    padding: var(--space-md);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    corner-shape: superellipse(2.4);
    box-shadow: var(--brut-shadow);
    font-family: var(--mono);
  }
  /* One line, like every panel label in the app: the kind, the file, the
     action. A dialog headline is a web page's, not a tool's. */
  .stack-head {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    min-width: 0;
  }
  .stack-kicker {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--space-2xs);
    color: var(--primary);
    font-size: var(--fs-2xs);
    font-weight: 700;
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .stack-kicker i {
    width: 0.4rem;
    height: 0.4rem;
    border-radius: var(--radius-pill);
    background: var(--primary);
  }
  .stack-file {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    color: var(--text-bright);
    font-size: var(--fs-2xs);
    font-weight: 700;
    letter-spacing: var(--track-wide);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .stack-tile {
    display: grid;
    gap: var(--space-2xs);
    min-width: 0;
    padding: var(--space-2xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
    color: var(--text-muted);
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover);
  }
  .stack-tile:hover,
  .stack-tile:focus-visible {
    border-color: var(--primary-border);
    color: var(--text-bright);
    outline: none;
  }
  .stack-thumb {
    display: block;
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: var(--media-bg);
  }
  .stack-thumb img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .is-result .stack-thumb {
    height: min(32vh, 18rem);
  }
  .stack-sources {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(9.5rem, 1fr));
    gap: var(--space-xs);
  }
  .stack-sources .stack-thumb {
    aspect-ratio: 3 / 2;
  }
  .stack-caption {
    display: flex;
    align-items: baseline;
    gap: var(--space-2xs);
    min-width: 0;
    font-size: var(--fs-2xs);
    letter-spacing: var(--track-wide);
  }
  .stack-index {
    flex: none;
    color: var(--primary);
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .stack-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
