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
  import Input from '../atoms/Input.svelte';

  let { value = $bindable(''), placeholder = '', autofocus = false } = $props();
</script>

<div class="sidebar-search">
  <Input type="search" bind:value {placeholder} {autofocus} aria-label={placeholder} />
  <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
    <circle cx="7" cy="7" r="4.5" fill="none" stroke="currentColor" stroke-width="1.4" />
    <path d="M10.5 10.5 14.5 14.5" fill="none" stroke="currentColor" stroke-width="1.4" />
  </svg>
</div>

<style>
  .sidebar-search {
    position: relative;
  }

  .sidebar-search :global(.kit-field) {
    grid-template-columns: 1fr;
    gap: 0;
  }

  .sidebar-search :global(.kit-field-input) {
    min-height: calc(var(--space-xl) + var(--space-xs));
    padding: var(--space-2xs) var(--space-xl) var(--space-2xs) var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    font-size: var(--fs-xs);
  }

  /* The full border above replaces the atom's lit bottom rule, so focus draws
     the app's accent line inside it. */
  .sidebar-search :global(.kit-field-input:focus) {
    border-bottom-color: var(--primary);
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }

  .sidebar-search svg {
    position: absolute;
    top: 50%;
    right: var(--space-xs);
    color: var(--text-muted);
    pointer-events: none;
    transform: translateY(-50%);
  }

  .sidebar-search:focus-within svg {
    color: var(--primary);
  }
</style>
