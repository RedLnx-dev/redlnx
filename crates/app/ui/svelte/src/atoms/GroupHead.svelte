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
  import MenuIcon from './MenuIcon.svelte';

  // With `ontoggle` the head folds the group under it, and `open` says how it is.
  let { label, count = null, open = true, ontoggle = null } = $props();
</script>

{#snippet name()}
  <span>{label}</span>
  {#if count !== null}<small>{count}</small>{/if}
{/snippet}

{#if ontoggle}
  <button type="button" class="group-head folds" aria-expanded={open} onclick={ontoggle}>
    <i><MenuIcon name="chevron-right" size={12} /></i>
    {@render name()}
  </button>
{:else}
  <div class="group-head">{@render name()}</div>
{/if}

<style>
  .group-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2xs);
    margin-top: var(--space-2xs);
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }
  .group-head span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .group-head:first-child {
    margin-top: 0;
  }
  .group-head.folds {
    align-items: center;
    width: 100%;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .group-head.folds span {
    flex: 1;
  }
  .group-head.folds i {
    display: flex;
    flex: none;
    transition: transform var(--dur-fast) var(--ease-hover);
  }
  .group-head.folds[aria-expanded='true'] i {
    transform: rotate(90deg);
  }
  .group-head.folds:hover,
  .group-head.folds:focus-visible {
    color: var(--text-bright);
  }
  .group-head.folds:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
</style>
