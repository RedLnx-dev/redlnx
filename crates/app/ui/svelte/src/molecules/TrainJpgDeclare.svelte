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
  import { JPG_DECLARED_GENRES, t } from '../lib/train-bridge.js';

  let { preflight = null, onback = () => {}, onstart = () => {} } = $props();

  let genre = $state('');
  let note = $state('');
  let name = $state('');

  const defaultName = $derived(
    basename(preflight?.folder) || 'JPG folder',
  );
  const packName = $derived(name.trim() || defaultName);
</script>

<div class="declare">
  {#if preflight}
    <section class="surface-panel">
      <p class="panel-title">{t('train.jpgSourceLabel')}</p>
      <p class="path">{preflight.folder}</p>
      <p class="line">{t('train.jpgCounts', { look: preflight.look_files, total: preflight.total_files })}</p>
      <p class="line muted">
        {t('train.jpgCountsSoftware', {
          edited: preflight.software_edited,
          sooc: preflight.software_sooc,
          unknown: preflight.software_unknown,
        })}
      </p>
      <p class="line muted">
        {preflight.grade === 'c2' ? t('train.jpgGradePairs') : t('train.jpgGradeOnly')}
      </p>
    </section>
  {/if}

  <section class="surface-panel">
    <p class="panel-title">{t('train.jpgDeclareTitle')}</p>
    <p class="line muted">{t('train.jpgDeclareHint')}</p>
    <div class="fields">
      <label>
        <span>{t('train.jpgDeclareGenre')}</span>
        <select bind:value={genre}>
          <option value="">{t('train.jpgDeclareGenreNone')}</option>
          {#each JPG_DECLARED_GENRES as option (option)}
            <option value={option}>{option}</option>
          {/each}
        </select>
      </label>
      <label>
        <span>{t('train.jpgDeclareNote')}</span>
        <input type="text" bind:value={note} placeholder={t('train.jpgDeclareNotePlaceholder')} />
      </label>
      <label>
        <span>{t('train.jpgPackName')}</span>
        <input type="text" bind:value={name} placeholder={defaultName} />
      </label>
    </div>
  </section>

  <section class="surface-panel">
    <p class="panel-title">{t('train.jpgLookOnlyTitle')}</p>
    <p class="line">{t('train.jpgLookOnlyBody')}</p>
  </section>

  <div class="actions">
    <button type="button" class="btn-ghost" onclick={onback}>{t('train.jpgBack')}</button>
    <button
      type="button"
      class="btn-primary"
      disabled={!preflight}
      onclick={() => onstart({ name: packName, genre, note: note.trim() })}
    >
      {t('train.jpgStart')}
    </button>
  </div>
</div>

<style>
  .declare {
    display: grid;
    gap: var(--space-md);
  }
  .surface-panel {
    padding: var(--space-md);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .panel-title {
    margin: 0 0 var(--space-sm);
    color: var(--primary);
    font-size: var(--fs-sm);
    font-weight: 700;
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .path {
    margin: 0 0 var(--space-2xs);
    overflow: hidden;
    color: var(--text-muted);
    font-family: var(--mono);
    font-size: var(--fs-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .line {
    margin: 0 0 var(--space-2xs);
    color: var(--text);
    font-size: var(--fs-xs);
    line-height: 1.55;
  }
  .muted {
    color: var(--text-muted);
  }
  .fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(14rem, 1fr));
    gap: var(--space-sm);
  }
  .fields label {
    display: grid;
    gap: var(--space-3xs);
  }
  .fields span {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-transform: uppercase;
  }
  .fields select,
  .fields input {
    min-height: 2.25rem;
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--text-bright);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    font: inherit;
    font-size: var(--fs-xs);
  }
  .fields select {
    text-transform: capitalize;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-xs);
  }
</style>
