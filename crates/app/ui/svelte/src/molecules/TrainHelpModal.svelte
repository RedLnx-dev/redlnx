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
  import EditDialog from './EditDialog.svelte';
  import { t } from '../lib/train-bridge.js';

  // What training means, in plain words, and what the run does in four
  // steps (profiling_core: read the edits, the deep pass, the fit, the pack).
  // The deep pass is the one that takes time; it runs in parallel batches.
  let { open = false, onclose } = $props();

  const STEPS = [
    { id: 'read', titleKey: 'train.flowRead', textKey: 'train.flowReadText' },
    { id: 'see', titleKey: 'train.flowSee', textKey: 'train.flowSeeText', slow: true },
    { id: 'learn', titleKey: 'train.flowLearn', textKey: 'train.flowLearnText' },
    { id: 'pack', titleKey: 'train.flowPack', textKey: 'train.flowPackText' },
  ];
</script>

<EditDialog {open} title={t('train.helpTitle')} medium {onclose}>
  <div class="train-help">
    <p>{t('train.helpPatterns')}</p>
    <p>{t('train.helpPacks')}</p>
  </div>
  <ol class="train-flow">
    {#each STEPS as step, index (step.id)}
      <li class="train-flow-step" class:slow={step.slow}>
        <span class="train-flow-dot">{String(index + 1).padStart(2, '0')}</span>
        <span class="train-flow-head">
          {t(step.titleKey)}
          {#if step.slow}
            <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
              <circle cx="8" cy="8" r="6.2" fill="none" stroke="currentColor" stroke-width="1.3" />
              <path d="M8 4.6V8l2.4 1.6" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
            </svg>
          {/if}
        </span>
        <span class="train-flow-text">{t(step.textKey)}</span>
      </li>
    {/each}
  </ol>
</EditDialog>

<style>
  .train-help {
    display: grid;
    gap: var(--space-md);
  }

  .train-help p {
    margin: 0;
    color: var(--text);
    font-size: var(--fs-sm);
    line-height: 1.6;
  }

  /* The run top to bottom: numbered rings joined by a thin line, the verb,
     then what the step does on one wide line. */
  .train-flow {
    display: grid;
    margin: var(--space-lg) 0 0;
    padding: var(--space-md) 0 0;
    border-top: 1px solid var(--border);
    list-style: none;
  }

  .train-flow-step {
    position: relative;
    display: grid;
    grid-template-columns: var(--space-xl) calc(var(--space-xl) * 3) minmax(0, 1fr);
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-xs);
    border-radius: var(--radius);
  }

  .train-flow-step.slow {
    background: var(--primary-bg);
  }

  .train-flow-step + .train-flow-step::before {
    content: '';
    position: absolute;
    bottom: calc(50% + var(--space-md));
    left: calc(var(--space-xs) + var(--space-xl) / 2);
    width: 1px;
    height: calc(100% - var(--space-xl));
    background: var(--border-light);
  }

  /* Above the joining line, which may run long when the rows differ in height. */
  .train-flow-dot {
    position: relative;
    z-index: 1;
    display: grid;
    place-items: center;
    width: var(--space-xl);
    height: var(--space-xl);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-pill);
    background: var(--bg-elevated);
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
  }

  .slow .train-flow-dot {
    border-color: var(--primary-border);
    color: var(--primary);
  }

  .train-flow-head {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .slow .train-flow-head {
    color: var(--primary);
  }

  .train-flow-text {
    color: var(--text-muted);
    font-size: var(--fs-xs);
    line-height: 1.5;
  }
</style>
