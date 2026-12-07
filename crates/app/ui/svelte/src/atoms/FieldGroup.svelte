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
  let { title = '', hint = '', children } = $props();
</script>

<section class="field-group">
  {#if title}<p class="field-group-title">{title}</p>{/if}
  {#if hint}<p class="field-group-hint">{hint}</p>{/if}
  {@render children?.()}
</section>

<style>
  .field-group {
    display: grid;
    gap: var(--space-2xs);
    min-width: 0;
  }

  .field-group-title {
    margin: 0;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .field-group-hint {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
</style>
