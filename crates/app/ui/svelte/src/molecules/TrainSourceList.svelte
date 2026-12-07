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
  import CoverPlaceholder from '../atoms/CoverPlaceholder.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import { t } from '../lib/train-bridge.js';

  // What was dropped on Train, one compact row per source. A source with edits
  // to learn from is a substyle: its samples, its name and genre, how many of
  // its photos were edited. One without stays listed, so a drop never vanishes.
  // Counts exist only once Train has counted (`counted`); while it counts the
  // row says so (`pending`).
  // Row: { id, kind, name, total, eligible, counted, pending, substyle: { name,
  // genre, needsConfirm, confirmed, samples } | null }.
  let { rows = [], genres = [], onrename, onsetgenre, onconfirmgenre, onremove } = $props();

  const SAMPLES = [0, 1, 2, 3];
</script>

<ul class="train-sources">
  {#each rows as row (row.id)}
    <li class="train-source" class:empty={!row.substyle}>
      <span class="train-source-thumbs">
        {#each SAMPLES as i (i)}
          {@const src = row.substyle?.samples?.[i]}
          <span class="train-source-thumb">
            {#if src}<img {src} alt="" />{:else if i === 0}<CoverPlaceholder name={row.name} dense />{/if}
          </span>
        {/each}
      </span>

      <span class="train-source-main">
        {#if row.substyle}
          <input
            class="train-source-name"
            value={row.substyle.name}
            aria-label={row.name}
            spellcheck={false}
            onchange={(event) => onrename?.(row.id, event.currentTarget.value)}
          />
        {/if}
        <span class="train-source-origin">
          <MenuIcon name={row.kind === 'folder' ? 'folder' : 'collection'} size={12} />
          {row.name}
        </span>
      </span>

      {#if row.substyle}
        <span class="train-source-genre">
          <select
            class="kit-select"
            value={row.substyle.genre}
            onchange={(event) => onsetgenre?.(row.id, event.currentTarget.value)}
          >
            {#each genres as genre (genre)}
              <option value={genre}>{genre}</option>
            {/each}
          </select>
          {#if row.substyle.needsConfirm}
            <button type="button" class="train-source-keep" onclick={() => onconfirmgenre?.(row.id)}>{t('train.genreKeep')}</button>
          {/if}
        </span>
        <span class="train-source-count">{t('train.sourceEdited', { eligible: row.eligible, total: row.total })}</span>
      {:else if row.pending}
        <span class="train-source-count reading"><Spinner size="var(--fs-sm)" label={t('train.sourceReading')} />{t('train.sourceReading')}</span>
      {:else if row.counted}
        <span class="train-source-count none">{t('train.sourceNoEdits', { total: row.total })}</span>
      {:else}
        <span></span>
      {/if}

      <button type="button" class="train-source-remove" aria-label={t('train.sourceRemove')} onclick={() => onremove?.(row.id)}>
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
        </svg>
      </button>
    </li>
  {/each}
</ul>

<style>
  .train-sources {
    display: grid;
    gap: var(--space-2xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .train-source {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto auto;
    align-items: center;
    gap: var(--space-md);
    padding: var(--space-xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }

  .train-source.empty {
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    background: var(--bg-subtle);
  }

  .train-source-thumbs {
    display: flex;
    gap: var(--space-3xs);
  }

  .train-source-thumb {
    display: grid;
    width: var(--space-2xl);
    aspect-ratio: 1;
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: var(--media-bg);
  }

  .empty .train-source-thumb:not(:first-child) {
    display: none;
  }

  .train-source-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .train-source-main {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .train-source-name {
    min-width: 0;
    padding: var(--space-3xs) 0;
    border: 0;
    border-bottom: 1px solid transparent;
    background: transparent;
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.3 var(--mono);
  }

  .train-source-name:hover {
    border-bottom-color: var(--border-light);
  }

  .train-source-name:focus {
    outline: none;
    border-bottom-color: var(--primary);
  }

  .train-source-origin {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    overflow: hidden;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .empty .train-source-origin {
    color: var(--text);
    font-size: var(--fs-xs);
  }

  .train-source-genre {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
  }

  .train-source-keep {
    padding: var(--space-3xs) var(--space-2xs);
    border: 0;
    background: transparent;
    color: var(--primary);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    cursor: pointer;
  }

  .train-source-count {
    color: var(--text);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .train-source-count.none {
    color: var(--warning);
  }

  .train-source-count.reading {
    display: inline-flex;
    align-items: center;
    gap: var(--space-xs);
    color: var(--text-muted);
  }

  .train-source-remove {
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 0;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
  }

  .train-source-remove:hover {
    background: var(--surface-hover);
    color: var(--text-bright);
  }
</style>
