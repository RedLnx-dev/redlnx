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
  import Spinner from '../atoms/Spinner.svelte';

  // `large`: the loader of a whole view, with its words under it.
  let { kind = 'empty', message = '', center = false, large = false } = $props();
</script>

{#if kind === 'loading'}
  <div class="lib-note lib-note-loading" class:center class:large>
    {#if large}
      <Spinner size="7.2rem" label={message} />
      <span aria-hidden="true">{message}</span>
    {:else}
      <Spinner label={message} />
    {/if}
  </div>
{:else}
  <p class="lib-note" class:center class:error={kind === 'error'} role={kind === 'error' ? 'alert' : undefined}>
    {message}
  </p>
{/if}

<style>
  .lib-note {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
  }

  .lib-note.error {
    color: var(--error);
  }

  .lib-note-loading {
    display: grid;
    place-items: center;
    padding: var(--space-lg);
  }

  /* In the middle of the view it loads, whatever stands above it. */
  .lib-note-loading.large {
    align-content: center;
    gap: var(--space-xs);
    min-height: 60vh;
    font: 600 var(--fs-2xs) / 1 var(--mono);
  }

  .lib-note.center {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    padding: 0;
  }
</style>
