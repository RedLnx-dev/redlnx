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
  import Tooltip from '../atoms/Tooltip.svelte';
  import { formatBytes } from '../lib/format-bytes.js';
  import { libraryThumbnail, libraryThumbnailUrl, t } from '../lib/library-bridge.js';
  import { basename, dirname } from '../../shared/path.js';

  let { group, keeper, similarity = null, disabled = false, onkeeper, onmerge } = $props();

  const reclaimable = $derived(
    group.copies
      .filter((copy) => copy.asset_id !== keeper)
      .reduce((sum, copy) => sum + (copy.bytes ?? 0), 0),
  );
  const duplicateCount = $derived(Math.max(group.copies.length - 1, 0));
  const thumbCopy = $derived(
    group.copies.find((copy) => copy.asset_id === group.default_keeper_asset_id) ?? group.copies[0],
  );
  const radioName = $derived(`keeper-${group.copies.map((copy) => copy.asset_id).join('-')}`);

  let thumbRevision = $state(0);
  const thumb = $derived.by(() => {
    void thumbRevision;
    return libraryThumbnailUrl(group.default_keeper_asset_id);
  });
  $effect(() => {
    const id = group.default_keeper_asset_id;
    let alive = true;
    libraryThumbnail(id, 'visible')
      .then(() => {
        if (alive) thumbRevision += 1;
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  });
</script>

<article class="dedup-group">
  {#if thumb}
    <img class="dedup-group-thumb" src={thumb} alt={basename(thumbCopy?.path)} />
  {:else}
    <span class="dedup-group-thumb dedup-group-thumb-empty" aria-hidden="true"></span>
  {/if}

  <div class="dedup-group-body">
    <header class="dedup-group-head">
      <div class="dedup-group-meta">
        <strong>{formatBytes(reclaimable)}</strong>
        <span>{t('catalog.dedupGroupCopies', { count: group.copies.length })}</span>
        {#if similarity !== null}
          <span>{t('catalog.dedupSimilarity', { percent: (similarity * 100).toFixed(1) })}</span>
        {/if}
        {#if group.cross_volume}
          <span class="dedup-group-volume">{t('catalog.dedupCrossVolume')}</span>
        {/if}
      </div>
      <Button variant="secondary" size="sm" {disabled} onclick={onmerge}>
        {t('catalog.dedupMergeGroup', { count: duplicateCount })}
      </Button>
    </header>

    <ul class="dedup-copies">
      {#each group.copies as copy (copy.file_id)}
        <li class:keeper={copy.asset_id === keeper}>
          <label class="dedup-copy">
            <input
              type="radio"
              name={radioName}
              value={copy.asset_id}
              checked={copy.asset_id === keeper}
              {disabled}
              onchange={() => onkeeper(copy.asset_id)}
            />
            <Tooltip text={copy.path} placement="top">
              <span class="dedup-copy-details">
                <span class="dedup-copy-name">{basename(copy.path)}</span>
                <span class="dedup-copy-path">{dirname(copy.path)}</span>
              </span>
            </Tooltip>
            {#if copy.asset_id === group.default_keeper_asset_id}
              <span class="dedup-copy-badge">{t('catalog.dedupOldest')}</span>
            {/if}
            <span class="dedup-copy-role" class:keep={copy.asset_id === keeper}>
              {#if copy.asset_id === keeper}
                {t('catalog.dedupKeep')}
              {:else}
                <svg viewBox="0 0 16 16" aria-hidden="true">
                  <path d="M3.5 5h9M6 5V3.5h4V5m1.5 0-.5 8H5L4.5 5M6.5 7v4M9.5 7v4" />
                </svg>
                {t('catalog.dedupTrash')}
              {/if}
            </span>
          </label>
        </li>
      {/each}
    </ul>
  </div>
</article>

<style>
  .dedup-group {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: start;
    gap: var(--space-sm);
    padding: var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
  }

  .dedup-group-thumb {
    width: calc(var(--space-xl) * 3);
    height: calc(var(--space-xl) * 3);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    object-fit: cover;
  }

  .dedup-group-thumb-empty {
    background: var(--bg-subtle);
  }

  .dedup-group-body {
    min-width: 0;
  }

  .dedup-group-head,
  .dedup-group-meta,
  .dedup-copy-role {
    display: flex;
    align-items: center;
  }

  .dedup-group-head {
    justify-content: space-between;
    gap: var(--space-sm);
    margin-bottom: var(--space-2xs);
  }

  .dedup-group-meta {
    min-width: 0;
    flex-wrap: wrap;
    gap: var(--space-2xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }

  .dedup-group-meta strong {
    color: var(--text-bright);
    font: 600 var(--fs-sm) / 1 var(--mono);
  }

  .dedup-group-volume,
  .dedup-copy-badge {
    flex: none;
    padding: 0 var(--space-3xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }

  .dedup-group-volume {
    border-color: var(--warning-border);
    color: var(--warning);
  }

  .dedup-copies {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .dedup-copies li {
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
  }

  .dedup-copies li.keeper {
    border-color: var(--success-border);
    background: var(--success-bg);
  }

  .dedup-copy {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-2xs);
    width: 100%;
    padding: var(--space-2xs);
    color: var(--text);
    cursor: pointer;
  }

  .dedup-copy input {
    width: var(--space-md);
    height: var(--space-md);
    margin: 0;
    accent-color: var(--success);
    cursor: pointer;
  }

  .dedup-copy input:disabled,
  .dedup-copy:has(input:disabled) {
    cursor: not-allowed;
  }

  .dedup-copy :global(.kit-tooltip) {
    width: 100%;
  }

  .dedup-copy-details {
    display: flex;
    min-width: 0;
    flex-direction: column;
    gap: var(--space-3xs);
  }

  .dedup-copy-name,
  .dedup-copy-path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .dedup-copy-name {
    color: var(--text-bright);
    font: 600 var(--fs-xs) / 1.2 var(--mono);
  }

  .dedup-copy-path {
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.2 var(--mono);
  }

  .dedup-copy-role {
    justify-content: flex-end;
    gap: var(--space-3xs);
    color: var(--error);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }

  .dedup-copy-role.keep {
    color: var(--success);
  }

  .dedup-copy-role svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-linecap: square;
    stroke-linejoin: miter;
  }
</style>
