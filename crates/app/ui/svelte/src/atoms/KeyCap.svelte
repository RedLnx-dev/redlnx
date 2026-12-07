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
  // The one key chip in the app: the shortcut label in the palette and in the
  // overlay list, and the physical key in the keyboard map. Presentation only --
  // what a key is occupied by is decided by the shortcut registry, never here.
  let {
    label = '',
    variant = 'chip',
    tone = 'bright',
    state = 'free',
    width = 1,
    hold = false,
    selected = false,
    onclick = null,
  } = $props();
</script>

{#if variant === 'key'}
  <button
    type="button"
    class="keycap keycap-key keycap-{state}"
    class:is-hold={hold}
    class:is-selected={selected}
    style:--keycap-width={width}
    aria-pressed={selected}
    {onclick}
  >{label}</button>
{:else}
  <kbd class="keycap keycap-chip keycap-tone-{tone}">{label}</kbd>
{/if}

<style>
  .keycap {
    padding: var(--space-3xs) var(--space-2xs);
    background: var(--bg-input);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-sm);
    font: 700 var(--fs-2xs) var(--mono);
    text-align: center;
  }
  .keycap-chip {
    display: inline-block;
    min-width: var(--space-xl);
  }
  .keycap-tone-bright {
    color: var(--text-bright);
  }
  .keycap-tone-primary {
    color: var(--primary);
  }
  .keycap-key {
    position: relative;
    flex: var(--keycap-width) 1 0;
    min-width: 0;
    height: var(--space-xl);
    overflow: hidden;
    color: var(--text-muted);
    border-color: var(--border);
    white-space: nowrap;
    text-overflow: ellipsis;
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-hover), color var(--dur-fast) var(--ease-hover);
  }
  .keycap-key:hover {
    border-color: var(--border-strong);
  }
  .keycap-busy {
    color: var(--primary);
    background: var(--primary-bg);
    border-color: var(--primary-border);
  }
  .keycap-conflict {
    color: var(--warning);
    background: var(--warning-bg);
    border-color: var(--warning-border);
  }
  .keycap-capturing {
    color: var(--text-bright);
    border-color: var(--primary);
    outline: 1px solid var(--primary);
  }
  .keycap-key.is-selected {
    color: var(--text-bright);
    border-color: var(--text-bright);
  }
  .keycap-key.is-hold::after {
    content: "";
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    height: var(--space-3xs);
    background: var(--accent-teal);
  }
</style>
