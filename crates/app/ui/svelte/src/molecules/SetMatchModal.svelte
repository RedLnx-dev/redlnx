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
  // "Match to this photo": the proposal before anything is written. Each tile
  // is the photo as the match writes it (the bridge's sample render).
  import Spinner from '../atoms/Spinner.svelte';
  import Modal from './Modal.svelte';
  import { setMatchPreview } from '../../features/manual-edit/api.js';
  import { fileSrc } from '../../core/tauri.js';
  import { t } from '../lib/i18n.js';

  let {
    open = false,
    photos = [],
    guidePath = '',
    heteroWarning = false,
    onconfirm,
    oncancel,
  } = $props();

  let previews = $state({});

  $effect(() => {
    if (!open) return;
    previews = {};
    let live = true;
    for (const photo of photos) {
      setMatchPreview(photo.path, photo.adjustments)
        .then((path) => { if (live) previews = { ...previews, [photo.path]: fileSrc(path) }; })
        .catch(() => { if (live) previews = { ...previews, [photo.path]: '' }; });
    }
    return () => { live = false; };
  });

  const changed = $derived(photos.filter((photo) => photo.changed).length);
</script>

<Modal
  {open}
  usePortal
  variant="squircle"
  tone="primary"
  kicker=""
  title={t('manualEdit.setMatch.title')}
  confirmLabel={t('manualEdit.setMatch.apply', { count: changed })}
  cancelLabel={t('manualEdit.setMatch.cancel')}
  {onconfirm}
  {oncancel}
>
  {#snippet body()}
    {#if heteroWarning}
      <p class="set-match-note">{t('manualEdit.setMatch.wide')}</p>
    {/if}
    <ul class="set-match-grid">
      {#each photos as photo (photo.path)}
        <li class:is-guide={photo.path === guidePath} class:is-outlier={photo.outlier}>
          {#if previews[photo.path]}
            <img src={previews[photo.path]} alt="" />
          {:else if previews[photo.path] === undefined}
            <Spinner />
          {/if}
          {#if photo.path === guidePath}
            <span class="set-match-tag">{t('manualEdit.setMatch.guide')}</span>
          {/if}
        </li>
      {/each}
    </ul>
  {/snippet}
</Modal>

<style>
  .set-match-note {
    margin: 0 0 var(--space-sm);
    color: var(--text-muted);
  }
  .set-match-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 4), 1fr));
    gap: var(--space-xs);
    max-height: 60vh;
    overflow: auto;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .set-match-grid li {
    position: relative;
    display: grid;
    place-items: center;
    aspect-ratio: 3 / 2;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--surface-inset);
    overflow: hidden;
  }
  .set-match-grid li.is-guide {
    border-color: var(--primary);
    box-shadow: 0 0 0 1px var(--primary);
  }
  .set-match-grid li.is-outlier {
    border-style: dashed;
  }
  .set-match-grid img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .set-match-tag {
    position: absolute;
    inset: auto auto var(--space-2xs) var(--space-2xs);
    padding: 0 var(--space-2xs);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
    font-size: var(--fs-xs);
  }
</style>
