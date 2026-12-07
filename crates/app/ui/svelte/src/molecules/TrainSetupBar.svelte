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
  import { untrack } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import Tooltip from '../atoms/Tooltip.svelte';
  import { t } from '../lib/train-bridge.js';

  // The foot of what was dropped on Train: the style's name, the pack it
  // trains into (a new one, or an alter ego whose corpus it joins), Advanced
  // (deep scene pass) and Train; under them, whether the style refines itself
  // from the photographer's corrections.
  let {
    name = '',
    deep = true,
    selfImprove = true,
    packs = [],
    packId = '',
    canStart = false,
    onname,
    onpack,
    ondeep,
    onselfimprove,
    onstart,
  } = $props();

  const seed = untrack(() => ({ name, deep }));
  let styleName = $state(seed.name);
  let deepScene = $state(seed.deep);
  let advanced = $state(false);

  $effect(() => {
    const next = name;
    untrack(() => {
      if (!styleName.trim()) styleName = next;
    });
  });
</script>

<div class="train-setup">
  <div class="train-setup-row">
    <label class="train-setup-field grow">
      <span>{t('train.setupName')}</span>
      <input class="form-input" bind:value={styleName} oninput={() => onname?.(styleName)} />
    </label>
    <label class="train-setup-field">
      <span>{t('train.setupPack')}</span>
      <select class="kit-select" value={packId} onchange={(event) => onpack?.(event.currentTarget.value)}>
        <option value="">{t('train.setupNewPack')}</option>
        {#each packs as pack (pack.id)}
          <option value={pack.id}>{pack.name}</option>
        {/each}
      </select>
    </label>
    <Button size="sm" variant="ghost" selected={advanced} aria-expanded={advanced} onclick={() => (advanced = !advanced)}>
      {t('train.setupAdvanced')}
    </Button>
    <Button variant="primary" disabled={!canStart} onclick={onstart}>
      <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
        <path d="M3 13V8M8 13V3M13 13V6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
      </svg>
      {t('train.start')}
    </Button>
  </div>
  <div class="train-setup-keep">
    <Tooltip text={t('train.setupSelfImproveHint')}>
      <Checkbox
        label={t('train.setupSelfImprove')}
        checked={selfImprove}
        onchange={(event) => onselfimprove?.(event.currentTarget.checked)}
      />
    </Tooltip>
  </div>
  {#if advanced}
    <div class="train-setup-advanced">
      <Checkbox
        label={t('train.setupDeep')}
        checked={deepScene}
        onchange={(event) => {
          deepScene = event.currentTarget.checked;
          ondeep?.(deepScene);
        }}
      />
    </div>
  {/if}
</div>

<style>
  .train-setup {
    display: grid;
    gap: var(--space-sm);
    padding-top: var(--space-sm);
    border-top: 1px solid var(--border);
  }

  .train-setup-row {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--space-sm);
  }

  .train-setup-field {
    display: grid;
    gap: var(--space-3xs);
    min-width: calc(var(--space-xl) * 6);
  }

  .train-setup-field.grow {
    flex: 1;
  }

  .train-setup-field span {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .train-setup-keep {
    justify-self: start;
  }

  .train-setup-advanced {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-lg);
    max-width: calc(var(--space-xl) * 24);
  }
</style>
