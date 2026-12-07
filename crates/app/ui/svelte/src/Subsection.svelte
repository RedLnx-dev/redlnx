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
  // Labelled divider inside a panel body. The optional `trailing` snippet puts
  // a caller-owned marker right of the label (Effects puts its on/off state
  // there).
  import { t } from './lib/i18n.js';

  let { labelKey, leading, trailing } = $props();
</script>

<div class="me-subsection">
  <span class="me-subsection-label">
    {#if leading}<span class="me-subsection-leading" aria-hidden="true">{@render leading()}</span>{/if}
    {t(labelKey)}
  </span>
  {@render trailing?.()}
</div>

<style>
  .me-subsection {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2xs);
    margin: var(--space-xs) 0 0;
    font-size: var(--fs-2xs);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
    color: var(--text-muted);
  }
  .me-subsection:first-child {
    margin-top: 0;
  }
  .me-subsection-label {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .me-subsection-leading {
    display: inline-grid;
    flex: none;
    place-items: center;
  }
</style>
