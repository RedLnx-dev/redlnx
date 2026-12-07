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
  // Where the training flag stops being invisible: the library-wide count of the
  // sources flagged for training, with the one action that undoes them all. The
  // truth is `library_train_sources` (the same resolver the train wizard reads),
  // never a UI-side tally. Renders nothing when no source is flagged.
  import Button from '../atoms/Button.svelte';
  import { t, libraryTrainSources, libraryTrainIncludeSet } from '../lib/library-bridge.js';
  import { libraryFilter, bumpLibraryData } from '../lib/library/library-filter.svelte.js';

  let sources = $state([]);
  let clearing = $state(false);
  let error = $state('');

  $effect(() => {
    void libraryFilter.dataRevision;
    libraryTrainSources()
      .then((rows) => (sources = rows || []))
      .catch(() => (sources = []));
  });

  const eligible = $derived(sources.reduce((sum, row) => sum + (row.eligible || 0), 0));

  async function clearAll() {
    clearing = true;
    error = '';
    try {
      for (const row of sources) {
        await libraryTrainIncludeSet(row.kind, row.key, false);
      }
      sources = [];
      bumpLibraryData();
    } catch (failure) {
      error = String(failure);
    } finally {
      clearing = false;
    }
  }
</script>

{#if sources.length}
  <div class="lib-trainflags">
    <span class="lib-trainflags-count">
      {t('catalog.trainFlaggedCount', { count: sources.length, eligible })}
    </span>
    <Button variant="secondary" size="sm" disabled={clearing} onclick={clearAll}>
      {t('catalog.trainFlaggedClear')}
    </Button>
    {#if error}
      <p class="lib-trainflags-error">{error}</p>
    {/if}
  </div>
{/if}

<style>
  .lib-trainflags {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2xs);
  }

  .lib-trainflags-count {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
  }

  .lib-trainflags-error {
    margin: 0;
    flex-basis: 100%;
    color: var(--error);
    font-size: var(--fs-xs);
  }
</style>
