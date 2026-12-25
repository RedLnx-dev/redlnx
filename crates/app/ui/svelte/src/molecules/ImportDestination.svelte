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
  import AlertMark from '../atoms/AlertMark.svelte';
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import SearchableCombobox from './SearchableCombobox.svelte';
  import { t } from '../lib/library-bridge.js';

  const MODES = [
    ['copy', 'catalog.importCopy', 'copy'],
    ['move', 'catalog.importMove', 'relocate'],
    ['inplace', 'catalog.importInPlace', 'pin'],
  ];

  let {
    mode = 'copy',
    destination = '',
    destinationMissing = false,
    collections = [],
    collectionId = '',
    duplicateCount = 0,
    duplicatesPending = false,
    movedCount = 0,
    skipDuplicates = true,
    styles = [],
    applyStyleId = '',
    autoCull = false,
    iptcTemplates = [],
    iptcTemplate = '',
    onmode,
    ondestination,
    onpickdestination,
    oncollection,
    oncreatecollection,
    onduplicates,
    onapplystyle,
    onautocull,
    oniptctemplate,
  } = $props();

  let creating = $state(false);
  let newName = $state('');
  let parentId = $state('');

  const collectionOptions = $derived([
    {
      value: '',
      label: t('catalog.importNoCollection'),
      group: t('catalog.importCollectionActions'),
    },
    ...collections.map((collection) => ({
      value: collection.id,
      label: collection.name ?? collection.label,
      meta: collection.parents || '',
      group: t('catalog.importCollection'),
    })),
  ]);

  const styleOptions = $derived([
    {
      value: '',
      label: t('catalog.importApplyNone'),
      group: t('catalog.importApplyDefault'),
    },
    ...styles.map((style) => ({
      value: style.id,
      label: style.name,
      group: t('catalog.importApplyStyles'),
    })),
  ]);

  const parentOptions = $derived([
    {
      value: '',
      label: t('catalog.importCollectionAtRoot'),
      group: t('catalog.importCollectionActions'),
    },
    ...collections.map((collection) => ({
      value: collection.id,
      label: collection.name ?? collection.label,
      meta: collection.parents || '',
      group: t('catalog.importCollection'),
    })),
  ]);

  // A new collection starts at the top level: the import target is not a parent.
  function startCreate() {
    parentId = '';
    creating = true;
  }

  async function submitCreate(event) {
    event.preventDefault();
    const name = newName.trim();
    if (!name) return;
    if ((await oncreatecollection?.({ name, parentId: parentId || null })) === false) return;
    newName = '';
    creating = false;
  }
</script>

<section class="import-destination">
  <div class="import-option-group">
    <h3>{t('catalog.importDestination')}</h3>
    <div class="import-mode" role="radiogroup" aria-label={t('catalog.importMode')}>
      {#each MODES as option (option[0])}
        <label>
          <input
            type="radio"
            name="import-mode"
            value={option[0]}
            checked={mode === option[0]}
            onchange={(event) => onmode?.(event.currentTarget.value)}
          />
          <span>
            <MenuIcon name={option[2]} size={14} />
            {t(option[1])}
          </span>
        </label>
      {/each}
    </div>
  </div>

  <div class="import-option-group">
    <span class="import-label" id="import-collection-label">{t('catalog.importCollection')}</span>
    <div class="import-collection-row">
      <SearchableCombobox
        id="import-collection"
        options={collectionOptions}
        value={collectionId}
        defaultValue=""
        placeholder={t('catalog.importNoCollection')}
        searchPlaceholder={t('catalog.importSearchCollections')}
        emptyLabel={t('catalog.importNoCollectionMatch')}
        selectedLabel={t('catalog.importCollectionSelected')}
        defaultLabel={t('catalog.importCollectionActions')}
        onchange={(value) => oncollection?.(value)}
        createLabel={(name) => t('catalog.importCollectionCreateNamed', { name })}
        oncreate={(name) => oncreatecollection?.({ name, parentId: null })}
      />
      <Button
        variant="secondary"
        size="sm"
        aria-label={t('catalog.importNewCollection')}
        onclick={() => (creating ? (creating = false) : startCreate())}
      >
        <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
          <path d="M8 3v10M3 8h10" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" />
        </svg>
      </Button>
    </div>
    {#if creating}
      <form class="import-create" onsubmit={submitCreate}>
        <span class="import-label">{t('catalog.importCollectionParent')}</span>
        <SearchableCombobox
          id="import-collection-parent"
          options={parentOptions}
          value={parentId}
          defaultValue=""
          placeholder={t('catalog.importCollectionAtRoot')}
          searchPlaceholder={t('catalog.importSearchCollections')}
          emptyLabel={t('catalog.importNoCollectionMatch')}
          selectedLabel={t('catalog.importCollectionSelected')}
          defaultLabel={t('catalog.importCollectionActions')}
          onchange={(value) => (parentId = value)}
        />
        <div class="import-create-row">
          <input bind:value={newName} placeholder={t('catalog.collectionsNamePlaceholder')} />
          <Button variant="secondary" size="sm" type="submit">
            {t('catalog.importCollectionCreate')}
          </Button>
        </div>
      </form>
    {/if}
  </div>

  {#if styles.length}
    <div class="import-option-group">
      <h3>{t('catalog.importApplyLabel')}</h3>
      <SearchableCombobox
        id="import-apply-style"
        options={styleOptions}
        value={applyStyleId}
        defaultValue=""
        placeholder={t('catalog.importApplyNone')}
        searchPlaceholder={t('catalog.importSearchStyles')}
        emptyLabel={t('catalog.importNoStyleMatch')}
        selectedLabel={t('catalog.importApplySelected')}
        defaultLabel={t('catalog.importApplyDefault')}
        onchange={(value) => onapplystyle?.(value)}
      />
    </div>
  {/if}

  {#if iptcTemplates.length}
    <div class="import-option-group">
      <h3>{t('iptc.title')}</h3>
      <select
        class="kit-select"
        aria-label={t('iptc.template')}
        value={iptcTemplate}
        onchange={(event) => oniptctemplate?.(event.currentTarget.value)}
      >
        <option value="">{t('iptc.templateNone')}</option>
        {#each iptcTemplates as entry (entry.name)}<option value={entry.name}>{entry.name}</option>{/each}
      </select>
    </div>
  {/if}

  <div class="import-option-group">
    <h3>{t('catalog.cullAssistKicker')}</h3>
    <Checkbox
      checked={autoCull}
      label={t('catalog.importAutoCull')}
      onchange={(event) => onautocull?.(event.currentTarget.checked)}
    />
  </div>

  <div class="import-option-group">
    <h3>{t('catalog.importDuplicatesTitle')}</h3>
    <Checkbox
      checked={skipDuplicates}
      label={t('catalog.importSkipDuplicates')}
      onchange={(event) => onduplicates?.(event.currentTarget.checked)}
    />
    {#if skipDuplicates && (duplicatesPending || duplicateCount > 0)}
      <div class="import-duplicates">
        <span class="import-duplicates-mark" aria-hidden="true"><AlertMark size={13} /></span>
        <span class="import-duplicates-count">
          {duplicatesPending
            ? t('catalog.importDuplicatesPending')
            : t('catalog.importDuplicates', { count: duplicateCount })}
        </span>
      </div>
    {/if}
  </div>

  {#if movedCount > 0}
    <p class="import-moved">{t('catalog.importMoved', { count: movedCount })}</p>
  {/if}

  <p class="import-grading-policy">{t('catalog.importGradingPolicy')}</p>

  {#if mode !== 'inplace'}
    <div class="import-target">
      <div class="import-label-row">
        <label class="import-target-label" for="import-destination-path">
          {t('catalog.importFolder')}
        </label>
        {#if destinationMissing}
          <span class="import-hint">{t('catalog.importFolderWillCreate')}</span>
        {/if}
      </div>
      <div class="import-path-row">
        <input
          id="import-destination-path"
          value={destination}
          oninput={(event) => ondestination?.(event.currentTarget.value)}
          placeholder={t('catalog.importChooseFolder')}
        />
        <Button variant="secondary" size="sm" onclick={onpickdestination}>
          {t('catalog.importBrowse')}
        </Button>
      </div>
    </div>
  {/if}
</section>

<style>
  .import-moved,
  .import-grading-policy {
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--mono);
  }

  .import-destination {
    display: flex;
    min-width: 0;
    min-height: 0;
    flex-direction: column;
    gap: var(--space-md);
    overflow-y: auto;
    padding: var(--space-sm);
    border-left: 1px solid var(--border);
    background: var(--bg-subtle);
  }

  .import-option-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
  }

  h3,
  .import-label {
    margin: 0;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

  .import-mode {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }

  .import-mode label {
    min-width: 0;
  }

  .import-mode label + label {
    border-left: 1px solid var(--border);
  }

  .import-mode input {
    position: absolute;
    opacity: 0;
  }

  .import-mode span {
    display: flex;
    min-height: calc(var(--space-xl) + var(--space-2xs));
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    padding: var(--space-2xs);
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1.2 var(--mono);
    text-align: center;
    text-transform: uppercase;
    cursor: pointer;
  }

  .import-mode input:checked + span {
    background: var(--primary);
    color: var(--primary-contrast);
  }

  .import-mode input:focus-visible + span {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  input:not([type='radio']) {
    width: 100%;
    min-width: 0;
    padding: var(--space-2xs) var(--space-xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-input);
    color: var(--text);
    font: 600 var(--fs-xs) / 1.3 var(--mono);
  }

  input:focus {
    outline: 1px solid var(--primary);
    outline-offset: var(--space-3xs);
  }

  .import-label-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2xs);
  }

  .import-hint {
    overflow: hidden;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.3 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .import-path-row,
  .import-collection-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: stretch;
    gap: var(--space-2xs);
  }

  .import-create-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: var(--space-2xs);
  }

  .import-create {
    display: grid;
    gap: var(--space-2xs);
    padding: var(--space-2xs);
    border: 1px dashed var(--border-light);
    border-radius: var(--radius);
  }

  .import-path-row input,
  .import-create input {
    flex: 1;
  }

  .import-duplicates {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: start;
    gap: var(--space-2xs);
    padding: var(--space-xs);
    border: 1px var(--warning-border-style) var(--warning);
    border-radius: var(--radius-sm);
    background: radial-gradient(circle at 100%, var(--bg-elevated), var(--bg-subtle));
  }

  .import-duplicates-count {
    color: var(--warning);
    font: 700 var(--fs-2xs) / 1.3 var(--mono);
    letter-spacing: var(--track-snug);
  }

  .import-duplicates-mark {
    display: grid;
    place-items: center;
    height: var(--fs-2xs);
    color: var(--warning);
  }

  .import-target {
    position: sticky;
    bottom: calc(var(--space-sm) * -1);
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    margin-top: auto;
    padding: var(--space-xs);
    border: 1px solid var(--primary-border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }

  .import-target-label {
    margin: 0;
    color: var(--text-bright);
    font: 700 var(--fs-xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-caps);
  }

</style>
