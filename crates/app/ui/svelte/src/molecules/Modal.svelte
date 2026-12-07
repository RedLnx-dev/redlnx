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
  // Scrim + decision panel: kicker, title, body, two-action footer. The host
  // owns the decision: `onconfirm` / `oncancel`, rendered only when `open`. The
  // scrim click, Esc and the ghost action cancel; the primary action confirms.
  // ModalShell gives it the keyboard of every dialog: focus in, trap, return.
  // `variant`: 'confirm' (square corners) or 'squircle' (rounded superellipse).
  // `tone` colours the kicker and primary action (danger by default).
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import ModalShell from './ModalShell.svelte';

  // `overlay: false` renders the panel inline, without the fixed scrim.
  let {
    open = true,
    overlay = true,
    usePortal = false,
    variant = 'confirm',
    tone = 'danger',
    kicker = 'Destructive action',
    title,
    message,
    body = null,
    checkboxLabel = '',
    checkboxChecked = false,
    oncheckboxchange,
    confirmLabel = 'Delete',
    cancelLabel = 'Keep pack',
    onconfirm,
    oncancel,
  } = $props();
</script>

<!-- Enter is left to the focused button: the panel opens on its cancel action. -->
<ModalShell
  {open}
  modal={overlay}
  overlayClass={overlay ? 'confirm-overlay decision-scrim overlay' : 'confirm-overlay decision-scrim'}
  dialogClass="decision-modal {variant} tone-{tone}"
  label={title}
  {usePortal}
  onclose={oncancel}
>
  <header>
    {#if kicker}<span class="kicker">{kicker}</span>{/if}
    <h1>{title}</h1>
  </header>
  {#if body}<div class="body">{@render body()}</div>
  {:else}<p>{message}</p>{/if}
  <footer class:with-checkbox={Boolean(checkboxLabel)}>
    <Button variant="ghost" onclick={oncancel}>{cancelLabel}</Button>
    {#if checkboxLabel}
      <div class="checkbox-row"><Checkbox label={checkboxLabel} checked={checkboxChecked} onchange={oncheckboxchange} /></div>
    {/if}
    {#if onconfirm}<Button variant={tone} onclick={onconfirm}>{confirmLabel}</Button>{/if}
  </footer>
</ModalShell>

<style>
  :global(.decision-scrim) {
    display: grid;
    place-items: center;
    padding: var(--space-md);
  }
  :global(.decision-scrim.overlay) {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    background: var(--modal-scrim);
  }
  :global(.decision-modal) {
    width: min(500px, 100%);
    background: var(--bg-elevated);
    border: 1px solid var(--border-light);
    box-shadow: var(--brut-shadow);
    font-family: var(--mono);
  }
  :global(.decision-modal:focus) {
    outline: none;
  }
  :global(.decision-modal.squircle) {
    border-radius: 22px;
  }

  header {
    padding: 1.2rem 1.3rem;
    border-bottom: 1px solid var(--border);
  }
  .kicker {
    font-size: var(--fs-2xs);
    font-weight: 700;
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  :global(.tone-danger) .kicker {
    color: var(--danger);
  }
  :global(.tone-primary) .kicker {
    color: var(--primary);
  }
  h1 {
    margin: var(--space-2xs) 0 0;
    color: var(--text-bright);
    font-size: var(--fs-md);
  }
  p,
  .body {
    margin: 0;
    padding: 1.2rem 1.3rem;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    line-height: 1.55;
  }
  .checkbox-row {
    display: flex;
    align-items: center;
    padding: var(--space-xs);
  }
  .body :global(p) { margin: 0; }
  .body :global(strong) { color: var(--text-bright); }
  footer {
    display: grid;
    grid-template-columns: 1fr 1fr;
    border-top: 1px solid var(--border);
  }
  footer.with-checkbox { grid-template-columns: auto minmax(0, 1fr) auto; }
  footer.with-checkbox .checkbox-row { border-inline: 1px solid var(--border); }
  footer.with-checkbox :global(.kit-btn:first-child) { border-right: 0; }
  /* Footer buttons span full cells; the divider sits between them. The composed
     Button is square by default — the squircle variant rounds only the outer
     bottom corners so the panel reads as one continuous superellipse. */
  footer :global(.kit-btn) {
    width: 100%;
    border: 0;
  }
  footer :global(.kit-btn:first-child) {
    border-right: 1px solid var(--border);
  }
</style>
