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
  // The label of an on/off switch (effects, lens blur): the host button owns the
  // click. Active closes the viewfinder corners in the accent, idle (switched on,
  // no visible effect) draws them neutral, off is plain text.
  let { state = 'off', children } = $props();
</script>

<span class="state-mark {state}">{@render children?.()}</span>

<style>
  .state-mark {
    position: relative;
    display: inline-flex;
    align-items: center;
    padding: var(--space-3xs) var(--space-2xs);
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-snug);
    white-space: nowrap;
  }
  .state-mark.idle {
    color: var(--text);
  }
  .state-mark.active {
    color: var(--text-bright);
  }
  .state-mark:is(.idle, .active)::before,
  .state-mark:is(.idle, .active)::after {
    content: "";
    position: absolute;
    width: var(--space-2xs);
    height: var(--space-2xs);
    border: 0 solid var(--text-muted);
  }
  .state-mark.active::before,
  .state-mark.active::after {
    border-color: var(--primary);
  }
  .state-mark::before {
    top: 0;
    left: 0;
    border-top-width: 1px;
    border-left-width: 1px;
  }
  .state-mark::after {
    right: 0;
    bottom: 0;
    border-right-width: 1px;
    border-bottom-width: 1px;
  }
</style>
