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
  import CloseButton from '../atoms/CloseButton.svelte';
  import ModalShell from './ModalShell.svelte';
  import { t } from '../lib/i18n.js';

  let {
    open = false,
    title,
    subtitle = null,
    kicker = null,
    wide = false,
    extraWide = false,
    compact = false,
    medium = false,
    anchorTop = false,
    keepMounted = false,
    onclose,
    children,
    footer,
  } = $props();

  const dialogClass = $derived(
    ['edit-dialog', wide && 'is-wide', extraWide && 'is-extra-wide', compact && 'is-compact', medium && 'is-medium'].filter(Boolean).join(' '),
  );
</script>

<ModalShell
  {open}
  {keepMounted}
  overlayClass={anchorTop ? 'edit-dialog-scrim is-anchored-top' : 'edit-dialog-scrim'}
  {dialogClass}
  label={title}
  usePortal={true}
  {onclose}
>
  <header>
    <div class="head-text">
      {#if kicker}<span class="kicker"><i></i>{kicker}</span>{/if}
      <h2>{title}</h2>
      {#if subtitle}<p>{subtitle}</p>{/if}
    </div>
    <CloseButton label={t('common.close')} onclick={onclose} />
  </header>
  <div class="body">{@render children?.()}</div>
  {#if footer}<footer>{@render footer()}</footer>{/if}
</ModalShell>

<style>
  :global(.edit-dialog-scrim) {
    position: fixed;
    inset: 0;
    z-index: calc(var(--z-float) + 2);
    display: grid;
    place-items: center;
    padding: var(--space-md);
    background: var(--modal-scrim);
  }
  /* For dialogs whose content expands in place: they grow downward instead
     of re-centering, so nothing above the expanded row moves. */
  :global(.edit-dialog-scrim.is-anchored-top) {
    place-items: start center;
    padding-top: var(--space-2xl);
  }
  :global(.edit-dialog) {
    position: relative;
    z-index: 1;
    display: grid;
    gap: var(--space-md);
    width: min(40rem, 100%);
    max-height: 90vh;
    overflow: auto;
    padding: var(--space-lg);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    corner-shape: superellipse(2.4);
    box-shadow: var(--brut-shadow);
    font-family: var(--mono);
  }
  :global(.edit-dialog.is-wide) {
    width: min(56rem, 100%);
  }
  :global(.edit-dialog.is-medium) {
    width: min(32rem, 100%);
  }
  :global(.edit-dialog.is-extra-wide) {
    width: min(76rem, 100%);
  }
  :global(.edit-dialog.is-compact) {
    gap: var(--space-sm);
    width: min(24rem, 100%);
    padding: var(--space-md);
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-md);
  }
  .head-text {
    display: grid;
    gap: var(--space-3xs);
  }
  .kicker {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    color: var(--primary);
    font-size: var(--fs-2xs);
    font-weight: 700;
    text-transform: uppercase;
  }
  .kicker i {
    width: 0.4rem;
    height: 0.4rem;
    background: var(--primary);
    border-radius: 50%;
  }
  h2 {
    margin: 0;
    color: var(--text-bright);
    font-size: var(--fs-lg);
  }
  header p {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }
  .body {
    display: grid;
    gap: var(--space-md);
  }
  :global(.edit-dialog.is-compact) .body {
    gap: var(--space-sm);
  }
  :global(.edit-dialog.is-compact) h2 {
    font-size: var(--fs-md);
  }
  footer {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-xs);
  }
</style>
