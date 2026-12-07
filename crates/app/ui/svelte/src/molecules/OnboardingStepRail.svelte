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
  import BrandLogo from '../atoms/BrandLogo.svelte';

  let { steps, current = 0, ongo } = $props();
</script>

<aside class="rail">
  <div class="brand" aria-label="RedLnx">
    <BrandLogo />
  </div>
  <ol>
    {#each steps as step, index (step.id)}
      {@const done = index < current}
      <li>
        <button
          type="button"
          class:active={index === current}
          class:done
          disabled={!done}
          aria-current={index === current ? 'step' : undefined}
          onclick={() => ongo?.(step.id)}
        >
          <span class="number">
            {#if done}
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M3.5 8.5l3 3 6-7" fill="none" stroke="currentColor" stroke-width="1.8" />
              </svg>
            {:else}
              {index + 1}
            {/if}
          </span>
          <span class="title">{step.title}</span>
        </button>
      </li>
    {/each}
  </ol>
</aside>

<style>
  .rail {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    gap: var(--space-lg);
    min-height: 0;
    padding: var(--space-md);
    border-right: 1px solid var(--border);
    background: var(--bg-subtle);
  }
  .brand {
    max-width: 100%;
    height: 2.4rem;
    aspect-ratio: 794.3 / 182.1;
    color: var(--text-bright);
  }
  ol {
    display: grid;
    align-content: start;
    gap: var(--space-2xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  button {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    width: 100%;
    padding: var(--space-xs) var(--space-sm);
    border: 1px solid transparent;
    border-radius: var(--radius);
    background: transparent;
    color: var(--text-muted);
    font: var(--fs-sm) / 1.3 var(--sans);
    text-align: left;
    text-transform: none;
    letter-spacing: normal;
  }
  button:disabled {
    cursor: default;
    opacity: 1;
  }
  button.done {
    color: var(--text);
    cursor: pointer;
  }
  button.done:hover {
    border-color: var(--border);
  }
  button.active {
    border-color: var(--border-light);
    background: var(--surface-hover);
    color: var(--text-bright);
  }
  .number {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: 1.6rem;
    height: 1.6rem;
    border: 1px solid var(--border-light);
    border-radius: 50%;
    font: 700 var(--fs-2xs) / 1 var(--mono);
  }
  .active .number {
    border-color: var(--text-bright);
    color: var(--text-bright);
  }
  .done .number {
    border-color: var(--border-light);
    background: var(--surface-glint-strong);
    color: var(--text-bright);
  }
  svg {
    width: 0.8rem;
    height: 0.8rem;
  }
</style>
