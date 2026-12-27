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
  import FilmLevels from './FilmLevels.svelte';
  import TabStrip from './TabStrip.svelte';
  import FilmWand from './molecules/FilmWand.svelte';
  import LoupeEyedropper from './molecules/LoupeEyedropper.svelte';
  import PickerRow from './molecules/PickerRow.svelte';
  import { pickFilmNegativeBase } from '../../features/manual-edit/api.js';
  import { showToast } from '../../shared/toast.js';
  import { requestOnEdit } from './lib/edit-request.js';
  import { OFF, STATE_LABEL } from './lib/effects-state.js';
  import { film, setBase, setStock } from './lib/film-negative.svelte.js';
  import { reveal } from './lib/motion-transitions.js';
  import { manualEdit, photoEdit } from './lib/store-bridge.js';
  import { t } from './lib/i18n.js';

  const settings = $derived(photoEdit.adjustments?.film_negative);
  const on = $derived(Boolean(settings?.enabled));
  const locked = $derived(!settings || photoEdit.loading || film.busy);
  const stocks = $derived([
    { key: 'off', label: t(STATE_LABEL[OFF]), disabled: locked },
    { key: 'Color', label: t('manualEdit.basic.color'), disabled: locked },
    { key: 'BlackAndWhite', label: t('manualEdit.basic.bwShort'), disabled: locked },
  ]);

  const report = (error) => showToast(String(error), 'error');
  const applyBase = (request) => requestOnEdit(manualEdit, request, ({ base }) => setBase(base));
</script>

<div class="film-negative">
  <PickerRow busy={film.busy}>
    {#snippet picker()}
      <LoupeEyedropper
        mode="film-base"
        labelKey="manualEdit.filmNegative.pickBase"
        cropToolKey="manualEdit.filmNegative.loupeCropTool"
        unavailableKey="manualEdit.filmNegative.loupeUnavailable"
        disabled={!on || locked}
        sample={pickFilmNegativeBase}
        apply={applyBase}
      />
    {/snippet}
    {#snippet field()}
      <TabStrip
        tabs={stocks}
        active={on ? settings.stock : 'off'}
        onselect={(key) => setStock(key === 'off' ? null : key).catch(report)}
      />
    {/snippet}
    {#snippet actions()}
      <FilmWand />
    {/snippet}
  </PickerRow>
  {#if on}
    <div class="film-negative-levels" transition:reveal>
      <FilmLevels />
    </div>
  {/if}
</div>

<style>
  .film-negative {
    container-type: inline-size;
    padding: var(--space-2xs) var(--space-sm) var(--space-xs);
  }
  .film-negative-levels {
    padding-top: var(--space-xs);
  }
</style>
