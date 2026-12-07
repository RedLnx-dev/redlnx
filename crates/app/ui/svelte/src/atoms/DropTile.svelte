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
  // The import tile at rail size: the whole tile is the drop target and the
  // button that opens the picker. `armed` while a file is dragged over the
  // window.
  let { label, armed = false, disabled = false, onclick } = $props();
</script>

<button type="button" class="drop-tile" class:armed {disabled} {onclick}>
  <svg viewBox="0 0 16 16" width="18" height="18" aria-hidden="true">
    <path class="drop-arrow" d="M8 2.5v8M4.5 7 8 10.5 11.5 7" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" />
    <path d="M3 13.5h10" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
  </svg>
  <span>{label}</span>
</button>

<style>
  .drop-tile {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-xs);
    width: 100%;
    min-width: 0;
    padding: var(--space-sm);
    border: 1px dashed var(--border-light);
    border-radius: 0;
    background: transparent;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1.3 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }
  .drop-tile:hover:not(:disabled),
  .drop-tile:focus-visible {
    outline: none;
    color: var(--text-bright);
    border-color: var(--text-muted);
  }
  .drop-tile.armed {
    border-style: solid;
    border-color: var(--primary);
    background: var(--primary-bg);
    color: var(--primary);
  }
  .drop-tile:disabled {
    cursor: not-allowed;
    opacity: 0.45;
  }
  .drop-tile:hover:not(:disabled) .drop-arrow,
  .drop-tile.armed .drop-arrow {
    animation: drop-bob 700ms var(--ease-loop) infinite alternate;
  }
  :global(:root[data-motion='off']) .drop-tile .drop-arrow {
    animation: none;
  }
  @keyframes drop-bob {
    from {
      transform: translateY(-1px);
    }
    to {
      transform: translateY(1.5px);
    }
  }
</style>
