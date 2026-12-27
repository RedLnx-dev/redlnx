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
  // The wand of a film negative: it measures the open photo, together with the
  // photos marked in the filmstrip when there are any.
  import AutoWbWand from '../atoms/AutoWbWand.svelte';
  import Button from '../atoms/Button.svelte';
  import { showToast } from '../../shared/toast.js';
  import { film, invert, invertRoll, rollFrames } from '../lib/film-negative.svelte.js';
  import { photoEdit } from '../lib/store-bridge.js';
  import { t } from '../lib/i18n.js';

  const settings = $derived(photoEdit.adjustments?.film_negative);
  const frames = $derived(settings?.enabled ? rollFrames(photoEdit.photoPath) : []);
  const title = $derived(frames.length
    ? t('manualEdit.stylePacks.applyToSelected', { count: frames.length + 1 })
    : t('manualEdit.filmNegative.measure'));
  const measure = () => (frames.length ? invertRoll(frames) : invert(settings.stock))
    .catch((error) => showToast(String(error), 'error'));
</script>

<Button size="sm" disabled={!settings?.enabled || photoEdit.loading || film.busy} onclick={measure} {title} aria-label={title}>
  <AutoWbWand busy={film.busy} />
  {#if frames.length}<span class="film-wand-count">{frames.length + 1}</span>{/if}
</Button>

<style>
  .film-wand-count {
    font-family: var(--font-mono);
    font-size: var(--fs-3xs);
  }
</style>
