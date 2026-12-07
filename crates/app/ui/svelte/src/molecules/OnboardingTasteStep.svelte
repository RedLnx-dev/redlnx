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

  let { tr, question, selected = '', index = 0, total = 0, counts = [], onselect, oncount } = $props();

  const segments = $derived(Array.from({ length: total }, (_, i) => i));

  // Keyboard selection (Left/Right arrows or 1/2) speeds through 10 or 15 pairs.
  $effect(() => {
    const onKeyDown = (event) => {
      if (event.repeat || event.metaKey || event.ctrlKey || event.altKey) return;
      const tag = event.target?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      const choices = question?.choices;
      if (!choices || choices.length < 2) return;
      if (event.key === 'ArrowLeft' || event.key === '1') {
        event.preventDefault();
        onselect?.(choices[0].id);
      } else if (event.key === 'ArrowRight' || event.key === '2') {
        event.preventDefault();
        onselect?.(choices[1].id);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  });
</script>

<section class="taste-step">
  <header class="taste-bar">
    <div class="taste-title">
      <h3>{question.title}</h3>
      <span class="counter">{index + 1} / {total}</span>
    </div>

    <div class="count-group" role="group" aria-label={tr('wizard.tasteCountLabel')}>
      <span class="count-label">{tr('wizard.tastePairsLabel')}</span>
      <div class="segments">
        {#each counts as count (count)}
          <button
            type="button"
            class="seg"
            class:active={count === total}
            aria-pressed={count === total}
            onclick={() => oncount?.(count)}
          >
            {count}
          </button>
        {/each}
      </div>
    </div>
  </header>

  <div class="progress-track" aria-hidden="true">
    {#each segments as seg (seg)}
      <span class="progress-seg" class:done={seg < index} class:current={seg === index}></span>
    {/each}
  </div>

  <div class="taste-grid">
    {#each question.choices as choice (choice.id)}
      <OnboardingChoiceCard
        title={choice.title}
        body={choice.body}
        photo={choice.photo}
        selected={selected === choice.id}
        onclick={() => onselect?.(choice.id)}
      />
    {/each}
  </div>

  <p class="taste-prior">{tr('wizard.tastePrior')}</p>
</section>

<style>
  .taste-step {
    box-sizing: border-box;
    display: grid;
    align-content: start;
    gap: var(--space-md);
    width: min(100%, 76rem);
    margin: 0 auto;
    padding: var(--space-sm) var(--space-md) var(--space-md);
  }

  .taste-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm) var(--space-md);
  }

  .taste-title {
    display: flex;
    align-items: baseline;
    gap: var(--space-sm);
  }

  h3 {
    margin: 0;
    color: var(--text-bright);
    font: 600 var(--fs-xl) / 1.2 var(--sans);
  }

  .counter {
    color: var(--text-muted);
    font: 600 var(--fs-xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    letter-spacing: var(--track-wide);
  }

  .count-group {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
  }

  .count-label {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .segments {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-input);
  }

  .seg {
    min-width: 2.2rem;
    padding: var(--space-2xs) var(--space-xs);
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font: 600 var(--fs-xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    letter-spacing: normal;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .seg:hover {
    background: var(--surface-hover);
    color: var(--text-bright);
  }

  .seg.active {
    background: var(--surface-glint-strong);
    color: var(--text-bright);
  }

  .seg:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .progress-track {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: 1fr;
    gap: var(--space-3xs);
  }

  .progress-seg {
    height: 2px;
    border-radius: var(--radius-sm);
    background: var(--border);
    transition: background-color var(--dur-fast) var(--ease-hover);
  }

  .progress-seg.done {
    background: var(--text-muted);
  }

  .progress-seg.current {
    background: var(--text-bright);
  }

  .taste-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-md);
  }

  .taste-grid :global(.photo) {
    aspect-ratio: 3 / 2;
  }

  .taste-grid :global(.copy) {
    gap: var(--space-2xs);
    padding: var(--space-md);
  }

  .taste-grid :global(.copy > span) {
    color: var(--text-muted);
  }

  .taste-prior {
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--sans);
  }

  @media (prefers-reduced-motion: reduce) {
    .seg,
    .progress-seg {
      transition: none;
    }
  }

  @media (max-width: 42rem) {
    .taste-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
