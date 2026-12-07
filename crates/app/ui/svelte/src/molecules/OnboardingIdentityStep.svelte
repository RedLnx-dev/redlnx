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
  import OnboardingChoiceCard from './OnboardingChoiceCard.svelte';

  let { options, selected = '', onselect } = $props();
</script>

<div class="identity-grid">
  {#each options as option (option.id)}
    <OnboardingChoiceCard
      title={option.title}
      body={option.body}
      notes={option.notes}
      photo={option.photo}
      selected={selected === option.id}
      onclick={() => onselect?.(option.id)}
    />
  {/each}
</div>

<style>
  /* Cards share the grid rows (subgrid) so titles, bodies and notes line up across columns. */
  .identity-grid {
    box-sizing: border-box;
    display: grid;
    width: min(100%, 64rem);
    height: 100%;
    min-height: calc(var(--space-xl) * 16);
    margin: 0 auto;
    padding: var(--space-md);
    grid-template-columns: repeat(2, minmax(0, 1fr));
    grid-template-rows: minmax(0, 1fr) auto auto auto;
    column-gap: var(--space-lg);
  }
  .identity-grid :global(.choice) {
    grid-row: span 4;
    grid-template-rows: subgrid;
  }
  .identity-grid :global(.copy) {
    display: contents;
  }
  .identity-grid :global(.copy strong) {
    padding: var(--space-md) var(--space-md) 0;
    font: 600 var(--fs-xl) / 1.2 var(--sans);
  }
  .identity-grid :global(.copy > span) {
    padding: var(--space-xs) var(--space-md) 0;
    font: var(--fs-base) / 1.55 var(--sans);
  }
  .identity-grid :global(.copy > .notes) {
    align-self: start;
    margin: var(--space-md);
    padding: var(--space-sm) 0 0;
    font: var(--fs-xs) / 1.5 var(--mono);
  }
  @media (max-width: 48rem) {
    .identity-grid {
      height: auto;
      grid-template-columns: 1fr;
      grid-template-rows: none;
      row-gap: var(--space-md);
    }
  }
</style>
