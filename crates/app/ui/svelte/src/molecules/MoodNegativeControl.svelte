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
  // Smart view tile of a film negative.
  import FilmLevels from '../FilmLevels.svelte';
  import TabStrip from '../TabStrip.svelte';
  import FilmWand from './FilmWand.svelte';
  import MoodDetailTile from './MoodDetailTile.svelte';
  import PickerRow from './PickerRow.svelte';
  import { showToast } from '../../shared/toast.js';
  import { film, filmShown, setStock, toggleFilmNegative } from '../lib/film-negative.svelte.js';
  import { photoEdit } from '../lib/store-bridge.js';
  import { t } from '../lib/i18n.js';

  const settings = $derived(photoEdit.adjustments?.film_negative);
  const on = $derived(Boolean(settings?.enabled));
  const locked = $derived(!settings || photoEdit.loading || film.busy);
  const stocks = $derived([
    { key: 'Color', label: t('manualEdit.basic.color'), disabled: locked },
    { key: 'BlackAndWhite', label: t('manualEdit.basic.bwShort'), disabled: locked },
  ]);
  const report = (error) => showToast(String(error), 'error');
</script>

{#if filmShown(photoEdit)}
  <div class="mood-negative">
    <MoodDetailTile
      name={t('mood.negative')}
      {on}
      smart
      disabled={locked}
      inert={!on}
      label={t('manualEdit.panels.filmNegative')}
      ontoggle={() => toggleFilmNegative().catch(report)}
    >
      {#snippet glyph()}
        <rect x="1.8" y="3" width="12.4" height="10" rx="1" />
        <path d="M1.8 5.6h12.4M1.8 10.4h12.4" />
      {/snippet}
      {#snippet tabs()}
        <PickerRow busy={film.busy}>
          {#snippet actions()}
            <TabStrip tabs={stocks} active={on ? settings.stock : null} onselect={(stock) => setStock(stock).catch(report)} />
            <FilmWand />
          {/snippet}
        </PickerRow>
      {/snippet}
      {#if on}<FilmLevels compact />{/if}
    </MoodDetailTile>
  </div>
{/if}

<style>
  .mood-negative {
    grid-column: 1 / -1;
    min-width: 0;
  }
  /* The height of the strips in the other tiles. */
  .mood-negative :global(.me-picker-actions :is(.kit-btn.sm, .me-tabstrip)) {
    min-height: var(--space-lg);
  }
  .mood-negative :global(.me-picker-actions .kit-btn.sm) {
    padding: 0 var(--space-3xs);
  }
</style>
