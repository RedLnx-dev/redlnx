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
  import Button from '../atoms/Button.svelte';
  import { EXPORT_NAME_TOKENS } from '../lib/export-filename.js';

  let { tr, template = $bindable('{name}'), preview = '' } = $props();
  let input = $state(null);
  let custom = $state(false);
  const MODES = [
    ['{name}', 'workbench.exportNameOriginal'],
    ['{name}_{n}', 'workbench.exportNameSequence'],
    ['{date}_{name}', 'workbench.exportNameDate'],
    ['{name}_{preset}', 'workbench.exportNameRecipe'],
  ];
  const mode = $derived(custom ? 'custom' : MODES.find(([value]) => value === template)?.[0] || 'custom');
  function choose(value) {
    custom = value === 'custom';
    if (!custom) template = value;
  }
  function insert(token) {
    const start = input?.selectionStart ?? template.length;
    const end = input?.selectionEnd ?? start;
    template = template.slice(0, start) + token + template.slice(end);
    input?.focus();
  }
</script>

<div class="naming-fields">
  <select class="kit-select" aria-label={tr('workbench.exportFileNames')} value={mode} onchange={(event) => choose(event.currentTarget.value)}>
    {#each MODES as [value, key] (value)}<option {value}>{tr(key)}</option>{/each}
    <option value="custom">{tr('workbench.exportNameCustom')}</option>
  </select>
  <output aria-live="polite">{preview}</output>
  {#if mode === 'custom'}
    <input class="form-input" aria-label={tr('post.exportNameTemplate')} bind:this={input} bind:value={template} spellcheck="false" />
    <div class="tokens">
      {#each EXPORT_NAME_TOKENS as token (token)}
        <Button variant="ghost" size="sm" onclick={() => insert(token)}>{token}</Button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .naming-fields {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-xs);
    min-width: 0;
  }
  output {
    flex: 1 1 calc(var(--space-xl) * 6);
    min-width: 0;
    overflow-wrap: anywhere;
    color: var(--text-bright);
    font-size: var(--fs-xs);
  }
  input,
  .tokens {
    flex: 1 1 100%;
  }
  .tokens {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2xs);
  }
</style>
