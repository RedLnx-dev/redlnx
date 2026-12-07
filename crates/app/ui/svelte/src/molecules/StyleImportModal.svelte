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
  import EditDialog from './EditDialog.svelte';
  import { listen } from '../lib/library-bridge.js';
  import {
    STYLE_IMPORT_EXTENSIONS,
    basename,
    extension,
    importCubeLut,
    importLrPresetFolder,
    importLrPresetFolderAt,
    importStyleFiles,
    pickStyleImportFiles,
    t,
  } from '../lib/styles-bridge.js';

  // The IMPORT of the Styles "+": one place for an exported style, develop presets
  // (one file or a folder of them) and LUTs, each sent where its extension
  // says. What came in is listed with what RedLnx approximates.
  let { open = false, onclose } = $props();

  let busy = $state(false);
  let outcomes = $state([]);

  $effect(() => {
    if (!open) return;
    outcomes = [];
    let disposed = false;
    let unlisten;
    listen('tauri://drag-drop', (event) => {
      const paths = event?.payload?.paths || [];
      if (paths.length) void importPaths(paths);
    }).then((dispose) => {
      if (disposed) dispose();
      else unlisten = dispose;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  async function run(task) {
    if (busy) return;
    busy = true;
    try {
      const rows = await task();
      if (rows?.length) outcomes = [...rows, ...outcomes];
    } finally {
      busy = false;
    }
  }

  function importPaths(paths) {
    return run(async () => {
      const rows = [];
      const styles = paths.filter((path) => STYLE_IMPORT_EXTENSIONS.includes(extension(path)));
      if (styles.length) rows.push(...(await importStyleFiles(styles)));
      for (const path of paths) {
        const kind = extension(path);
        if (STYLE_IMPORT_EXTENSIONS.includes(kind)) continue;
        try {
          if (kind === 'cube') {
            const lut = await importCubeLut(path);
            rows.push({ file: basename(path), name: lut.label, status: lut.duplicate ? 'duplicate' : 'imported' });
          } else if (!kind) {
            rows.push(...((await importLrPresetFolderAt(path)) || []));
          } else {
            rows.push({ file: basename(path), status: 'error', error: t('styles.importUnknown') });
          }
        } catch (error) {
          rows.push({ file: basename(path), status: 'error', error: String(error) });
        }
      }
      return rows;
    });
  }

  async function chooseFiles() {
    const paths = await pickStyleImportFiles([...STYLE_IMPORT_EXTENSIONS, 'cube']);
    if (paths.length) await importPaths(paths);
  }

  const label = (outcome) =>
    outcome.status === 'imported'
      ? t('styles.importOutcomeImported')
      : outcome.status === 'updated'
        ? t('styles.importOutcomeUpdated')
        : outcome.status === 'duplicate'
          ? t('styles.importOutcomeDuplicate')
          : outcome.error || t('styles.importOutcomeError');
</script>

<EditDialog {open} title={t('styles.importTitle')} onclose={() => !busy && onclose?.()}>
  <div class="style-import-drop">
    <span>{t('styles.importDrop')}</span>
    <div class="style-import-actions">
      <Button variant="secondary" size="sm" disabled={busy} onclick={chooseFiles}>{t('catalog.importBrowseFiles')}</Button>
      <Button variant="ghost" size="sm" disabled={busy} onclick={() => run(importLrPresetFolder)}>{t('styles.importFolderAction')}</Button>
    </div>
  </div>
  {#if busy}<p class="style-import-busy">{t('styles.importRunning')}</p>{/if}
  {#if outcomes.length}
    <ul class="style-import-results">
      {#each outcomes as outcome, index (`${outcome.file}:${index}`)}
        <li class:err={outcome.status === 'error'}>
          <span>{outcome.name || outcome.file}</span>
          <em>{label(outcome)}</em>
          {#if outcome.approximations?.length}
            <ul>
              {#each outcome.approximations as row, rowIndex (rowIndex)}
                <li>{t(`styles.approximation.${row.kind}`, { detail: row.detail ?? '' })}</li>
              {/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</EditDialog>

<style>
  .style-import-drop {
    display: grid;
    justify-items: center;
    gap: var(--space-sm);
    padding: var(--space-xl) var(--space-lg);
    border: 1px dashed var(--border-light);
    border-radius: var(--radius-lg);
    color: var(--text-muted);
    font-size: var(--fs-sm);
    text-align: center;
  }

  .style-import-actions {
    display: flex;
    gap: var(--space-2xs);
  }

  .style-import-busy {
    margin: var(--space-sm) 0 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .style-import-results {
    display: grid;
    gap: var(--space-2xs);
    margin: var(--space-md) 0 0;
    padding: 0;
    list-style: none;
  }

  .style-import-results > li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: var(--space-3xs) var(--space-sm);
    color: var(--text);
    font: var(--fs-xs) / 1.4 var(--mono);
  }

  .style-import-results em {
    color: var(--success);
    font-style: normal;
  }

  .style-import-results li.err em {
    color: var(--error);
  }

  .style-import-results ul {
    grid-column: 1 / -1;
    margin: 0;
    padding-left: var(--space-md);
    color: var(--text-muted);
  }
</style>
