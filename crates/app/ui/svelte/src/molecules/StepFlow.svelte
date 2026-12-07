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
  // The steps of a running job across its page: numbered rings joined by a
  // line that lights up to the step at work.
  let { steps = [], current = 0 } = $props();

  const pad = (value) => String(value).padStart(2, '0');
</script>

<ol class="step-flow">
  {#each steps as label, index (index)}
    <li class:done={index < current} class:active={index === current} aria-current={index === current ? 'step' : undefined}>
      <span class="step-flow-step"><span class="step-flow-dot">{pad(index + 1)}</span>{label}</span>
    </li>
  {/each}
</ol>

<style>
  .step-flow {
    display: flex;
    flex: none;
    align-items: center;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .step-flow li {
    display: flex;
    align-items: center;
  }

  .step-flow li + li {
    flex: 1;
  }

  .step-flow li + li::before {
    content: '';
    flex: 1;
    height: 1px;
    margin: 0 var(--space-sm);
    background: var(--border-light);
  }

  .step-flow li.done::before,
  .step-flow li.active::before {
    background: var(--primary-border);
  }

  .step-flow-step {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    padding: var(--space-xs) var(--space-sm) var(--space-xs) var(--space-xs);
    border-radius: var(--radius);
    color: var(--text-muted);
    font: 700 var(--fs-sm) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .step-flow-dot {
    display: grid;
    place-items: center;
    width: var(--space-xl);
    height: var(--space-xl);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
    font-size: var(--fs-2xs);
  }

  .done .step-flow-step {
    color: var(--text);
  }

  .active .step-flow-step {
    background: var(--primary-bg);
    color: var(--primary);
  }

  .active .step-flow-dot {
    border-color: var(--primary-border);
  }
</style>
