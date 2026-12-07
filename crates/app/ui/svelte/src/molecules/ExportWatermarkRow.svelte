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
  import SearchableCombobox from './SearchableCombobox.svelte';
  import { fromWireDefinition } from '../lib/watermark.js';
  import { watermarkCheck, watermarkDefinitionsList } from '../lib/watermark-bridge.js';
  import { migrateLegacyWatermarks } from '../lib/watermark-migration.js';

  let { tr, selected = $bindable(''), onedit } = $props();

  let definitions = $state([]);
  let unreadable = $state([]);
  let migrated = $state([]);
  let check = $state({ errors: [], warnings: [] });

  const options = $derived([
    { value: '', label: tr('post.watermarkNone'), group: tr('post.watermarkGroup') },
    ...definitions.map((definition) => ({
      value: definition.name,
      label: definition.name,
      group: tr('post.watermarkGroup'),
    })),
  ]);

  async function load() {
    const listing = await watermarkDefinitionsList().catch(() => null);
    if (!listing) return;
    let rows = (listing.definitions || []).map(fromWireDefinition);
    unreadable = listing.unreadable || [];
    migrated = await migrateLegacyWatermarks(rows).catch(() => []);
    if (migrated.length) {
      const again = await watermarkDefinitionsList().catch(() => null);
      if (again) rows = (again.definitions || []).map(fromWireDefinition);
    }
    definitions = rows;
    if (selected && !definitions.some((definition) => definition.name === selected)) selected = '';
  }

  $effect(() => {
    void load();
  });

  $effect(() => {
    if (!selected) {
      check = { errors: [], warnings: [] };
      return;
    }
    let live = true;
    watermarkCheck(selected)
      .then((result) => {
        if (live) check = result ?? { errors: [], warnings: [] };
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  });
</script>

<div class="watermark-row">
  <SearchableCombobox
    id="export-watermark"
    {options}
    value={selected}
    placeholder={tr('post.watermarkNone')}
    searchPlaceholder={tr('post.watermarkSearch')}
    emptyLabel={tr('post.watermarkLibraryEmpty')}
    selectedLabel={tr('post.watermarkGroupSelected')}
    footerLabel={tr('post.watermarkEdit')}
    onchange={(value) => (selected = value)}
    onfooter={onedit}
  />

  {#each check.errors as error (error)}
    <p class="line error" role="alert">{error}</p>
  {/each}
  {#each check.warnings as warning (warning)}
    <p class="line warning">{warning}</p>
  {/each}
  {#each unreadable as entry (entry)}
    <p class="line warning">{entry}</p>
  {/each}
  {#if migrated.length}
    <p class="line">{tr('post.watermarkMigrated', { names: migrated.join(', ') })}</p>
  {/if}
</div>

<style>
  .watermark-row {
    display: grid;
    gap: var(--space-2xs);
  }

  .line {
    margin: 0;
    font-size: var(--fs-2xs);
  }

  .line.error {
    color: var(--error);
  }

  .line.warning {
    color: var(--warning);
  }
</style>
