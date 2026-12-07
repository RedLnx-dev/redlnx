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
  import OnboardingPhoto from '../atoms/OnboardingPhoto.svelte';

  let {
    title,
    body,
    notes = [],
    photo = null,
    selected = false,
    onclick,
  } = $props();
</script>

<button type="button" class="choice" class:selected aria-pressed={selected} {onclick}>
  {#if photo}<OnboardingPhoto {...photo} />{/if}
  <span class="copy">
    <strong>{title}</strong>
    <span>{body}</span>
    {#if notes.length}
      <span class="notes">
        {#each notes as note (note)}<span>{note}</span>{/each}
      </span>
    {/if}
  </span>
</button>

<style>
  .choice {
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
    min-width: 0;
    overflow: hidden;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-subtle);
    color: var(--text);
    text-align: left;
    text-transform: none;
    letter-spacing: normal;
    cursor: pointer;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover),
      transform var(--dur-press) var(--ease-out);
  }
  .choice:hover {
    border-color: var(--text-muted);
    background: var(--surface-hover);
  }
  .choice.selected {
    border-color: var(--text-bright);
    background: var(--surface-hover);
  }
  .choice:active {
    transform: translateY(1px);
  }
  .choice:focus-visible {
    outline: none;
    border-color: var(--text-bright);
    box-shadow: var(--focus-ring);
  }
  .copy {
    display: grid;
    gap: var(--space-3xs);
    padding: var(--space-sm);
  }
  .copy strong {
    color: var(--text-bright);
    font: 600 var(--fs-md) / 1.2 var(--sans);
  }
  .copy > span {
    color: var(--text);
    font: var(--fs-sm) / 1.5 var(--sans);
  }
  .copy > .notes {
    display: grid;
    gap: var(--space-3xs);
    margin-top: var(--space-xs);
    padding-top: var(--space-xs);
    border-top: 1px solid var(--border);
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--mono);
  }
</style>
