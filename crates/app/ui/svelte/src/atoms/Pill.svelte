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
  // Pill — a badge that only informs (Beta, Installed, new models): a filled
  // stamp with no frame. Clickable states use StateMark; keywords are their own
  // tag in ViewerInfoPanel.
  //
  //   default — neutral stamp
  //   active  — something new or on
  let { variant = 'default', children, ...rest } = $props();
</script>

<span class="kit-pill {variant}" {...rest}>{@render children?.()}</span>

<style>
  .kit-pill {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    background: var(--pill-bg);
    color: var(--pill-fg);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-transform: uppercase;
    letter-spacing: var(--track-tight);
    white-space: nowrap;
  }

  /* variant -> the two driving tokens (the single point of divergence) */
  .kit-pill.default {
    --pill-bg: var(--text);
    --pill-fg: var(--bg-elevated);
  }
  .kit-pill.active {
    --pill-bg: var(--primary);
    --pill-fg: var(--primary-contrast);
  }
  /* On a dark panel a full-text stamp glares and white on the accent fades:
     a dimmer stamp, and "new" as accent text on its tint. */
  :global(:root:not([data-scheme="light"])) .kit-pill.default {
    --pill-bg: color-mix(in srgb, var(--text) 72%, var(--bg-elevated));
  }
  :global(:root:not([data-scheme="light"])) .kit-pill.active {
    --pill-bg: var(--primary-bg);
    --pill-fg: var(--primary);
  }
</style>
