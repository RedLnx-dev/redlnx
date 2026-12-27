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
  // One row of the develop panel that reads the photo: the eyedropper, the
  // field it fills, and at the end a mode switch with its automatic button.
  let { picker = null, field = null, actions, busy = false, children = null } = $props();
</script>

<div class="me-picker-row" class:no-field={!field}>
  {@render picker?.()}
  {@render field?.()}
  <div class="me-picker-actions" aria-busy={busy}>
    {@render actions()}
  </div>
  {@render children?.()}
</div>

<style>
  .me-picker-row {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    column-gap: var(--space-2xs);
  }
  .me-picker-row.no-field {
    grid-template-columns: auto auto;
  }
  .me-picker-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    white-space: nowrap;
  }
  /* Eyedropper, field, mode switch and button share one height. */
  .me-picker-actions :global(.kit-btn),
  .me-picker-row :global(.me-tabstrip),
  .me-picker-row :global(.me-dropdown-select) {
    min-height: var(--space-xl);
  }
  .me-picker-actions :global(.kit-btn) {
    --kit-corners: none;
    min-width: var(--space-xl);
    padding-inline: 0;
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-input);
  }
  .me-picker-actions :global(.kit-btn:hover:not(:disabled)) {
    border-color: var(--primary-border);
    background: var(--surface-hover);
  }
  @container (max-width: 300px) {
    .me-picker-row {
      grid-template-columns: auto minmax(0, 1fr);
      row-gap: var(--space-2xs);
    }
    .me-picker-actions {
      grid-column: 2;
      justify-content: flex-end;
    }
  }
</style>
