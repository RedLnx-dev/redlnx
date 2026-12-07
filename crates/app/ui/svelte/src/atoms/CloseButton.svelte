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
  // The close of a dialog, a panel or a row. Quiet at rest: a thin muted
  // cross and nothing round it. Pointed at, the two corner brackets every
  // button wears come in round it and the cross gives a quarter turn.
  let { label, disabled = false, onclick } = $props();
</script>

<button class="close-button" type="button" aria-label={label} {disabled} {onclick}>
  <svg viewBox="0 0 16 16" aria-hidden="true">
    <path d="M4 4l8 8M12 4l-8 8" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" />
  </svg>
</button>

<style>
  .close-button {
    --corner: var(--space-2xs);
    position: relative;
    display: inline-grid;
    flex: none;
    place-items: center;
    width: calc(var(--space-md) + var(--space-sm));
    height: calc(var(--space-md) + var(--space-sm));
    padding: 0;
    border: 0;
    border-radius: 0;
    color: var(--text-muted);
    background: transparent;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      transform var(--dur-press) var(--ease-out);
  }

  /* The brackets wait outside the button, unseen, and close on the cross. */
  .close-button::before,
  .close-button::after {
    content: "";
    position: absolute;
    width: var(--corner);
    height: var(--corner);
    border: 0 solid transparent;
    transition:
      inset var(--dur-base) var(--ease-out),
      border-color var(--dur-fast) var(--ease-hover);
  }

  .close-button::before {
    top: calc(var(--space-3xs) * -1);
    left: calc(var(--space-3xs) * -1);
    border-top-width: 1.5px;
    border-left-width: 1.5px;
  }

  .close-button::after {
    right: calc(var(--space-3xs) * -1);
    bottom: calc(var(--space-3xs) * -1);
    border-right-width: 1.5px;
    border-bottom-width: 1.5px;
  }

  .close-button:hover:not(:disabled) {
    color: var(--text-bright);
  }

  .close-button:hover:not(:disabled)::before {
    top: var(--space-3xs);
    left: var(--space-3xs);
    border-color: var(--text-muted);
  }

  .close-button:hover:not(:disabled)::after {
    right: var(--space-3xs);
    bottom: var(--space-3xs);
    border-color: var(--text-muted);
  }

  .close-button:active:not(:disabled) {
    transform: scale(0.9);
  }

  .close-button:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  .close-button:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  svg {
    width: var(--space-md);
    height: var(--space-md);
    transition: transform var(--dur-spring) var(--ease-spring);
  }

  .close-button:hover:not(:disabled) svg {
    transform: rotate(90deg);
  }
</style>
