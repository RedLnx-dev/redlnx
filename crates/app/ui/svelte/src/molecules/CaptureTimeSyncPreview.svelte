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
  import { t } from '../lib/library-bridge.js';

  let { rows = [], delta, changed = false } = $props();
</script>

<div class="preview">
  <div class="heading">
    <p>{t('catalog.timeSyncPreview')}</p>
    <strong class:noChange={!changed}>{delta}</strong>
  </div>
  {#each rows as row}
    <div class="row">
      <span class="file-name">{row.name}</span>
      <span class="moment">
        <small>{t('catalog.timeSyncBefore')}</small>
        <time>{row.before}</time>
      </span>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="M2 8h11M9 4l4 4-4 4" fill="none" stroke="currentColor" stroke-width="1.4" />
      </svg>
      <span class="moment after">
        <small>{t('catalog.timeSyncAfter')}</small>
        <time>{row.after}</time>
      </span>
      <b class:noChange={!changed}>{delta}</b>
    </div>
  {/each}
</div>

<style>
  .preview {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    padding: var(--space-sm);
    border: 1px solid var(--border);
    background: var(--bg-subtle);
  }

  .heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
  }

  .heading p {
    margin: 0;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .heading strong,
  .row > b {
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--primary-border);
    border-radius: var(--radius);
    color: var(--primary);
    background: var(--primary-bg);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .row {
    display: grid;
    grid-template-columns: minmax(8rem, 1fr) minmax(10rem, auto) auto minmax(10rem, auto) auto;
    align-items: center;
    gap: var(--space-xs);
    padding-top: var(--space-2xs);
    border-top: 1px solid var(--border);
    font: var(--fs-xs) / 1.4 var(--mono);
  }

  .file-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .moment {
    display: grid;
    gap: var(--space-3xs);
  }

  .moment small {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  .moment time {
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .moment.after time {
    color: var(--text-bright);
  }

  .row > svg {
    width: var(--space-sm);
    height: var(--space-sm);
    color: var(--text-muted);
  }

  .heading strong.noChange,
  .row > b.noChange {
    border-color: var(--border-light);
    color: var(--text-muted);
    background: var(--bg-input);
  }

  @media (max-width: 42rem) {
    .row {
      grid-template-columns: 1fr;
    }

    .row > svg {
      transform: rotate(90deg);
    }
  }
</style>
