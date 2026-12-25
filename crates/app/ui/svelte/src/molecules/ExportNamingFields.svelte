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
  import NameTemplateField from './NameTemplateField.svelte';
  import { EXPORT_NAME_TOKENS } from '../lib/export-filename.js';

  let { tr, template = $bindable('{name}'), preview = '', sample = null } = $props();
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
</script>

<div class="naming-fields">
  <select class="kit-select" aria-label={tr('workbench.exportFileNames')} value={mode} onchange={(event) => choose(event.currentTarget.value)}>
    {#each MODES as [value, key] (value)}<option {value}>{tr(key)}</option>{/each}
    <option value="custom">{tr('workbench.exportNameCustom')}</option>
  </select>
  <output aria-live="polite">{preview}</output>
  {#if mode === 'custom'}
    <NameTemplateField {tr} bind:template tokens={EXPORT_NAME_TOKENS} exporting {sample} label={tr('post.exportNameTemplate')} />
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
</style>
