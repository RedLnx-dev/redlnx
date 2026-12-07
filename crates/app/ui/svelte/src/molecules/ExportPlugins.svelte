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
  import { invoke } from '../../core/tauri.js';
  import Pill from '../atoms/Pill.svelte';
  import Dropdown from '../Dropdown.svelte';
  import PluginParameters from './PluginParameters.svelte';
  import PluginAuthorization from './PluginAuthorization.svelte';
  let { plugins = $bindable([]), open = false, available = true, tr } = $props();
  let installed = $state([]);
  let authorization = $state(null);
  let error = $state('');
  let attempted = $state(false);
  const slots = ['smart', 'upscale'];
  const availableSlots = $derived(slots.filter((slot) => installed.some((item) => item.manifest.capabilities.includes(slot)) || (attempted && plugins.some((plugin) => plugin.slot === slot))));
  async function refresh() {
    installed = [];
    error = '';
    try { installed = await invoke('plugin_list'); }
    catch (failure) { error = String(failure); }
  }
  $effect(() => { if (open) untrack(refresh); });
  function select(slot, id) {
    const manifest = installed.find((item) => item.manifest.id === id)?.manifest;
    const remaining = plugins.filter((plugin) => plugin.slot !== slot);
    plugins = manifest ? [...remaining, { plugin_id: id, slot, parameters: Object.fromEntries(Object.entries(manifest.parameters).map(([key, spec]) => [key, spec.default])) }].sort((left, right) => slots.indexOf(left.slot) - slots.indexOf(right.slot)) : remaining;
  }
  function parameter(slot, key, value) {
    plugins = plugins.map((plugin) => plugin.slot === slot ? { ...plugin, parameters: { ...plugin.parameters, [key]: value } } : plugin);
  }
  export async function authorize(selections) {
    attempted = true;
    return authorization.authorize(selections);
  }
</script>

{#if available && availableSlots.length}
  <span class="export-label">{tr('plugins.title')} <Pill>{tr('plugins.beta')}</Pill></span>
  <div class="plugin-fields">
  {#each availableSlots as slot (slot)}
    {@const selected = plugins.find((plugin) => plugin.slot === slot)}
    {@const plugin = installed.find((plugin) => plugin.manifest.id === selected?.plugin_id)}
    <Dropdown value={selected?.plugin_id || ''} spec={{ labelKey: `plugins.${slot}`, options: [{ value: '', labelKey: 'plugins.none' }, ...(selected && !plugin ? [{ value: selected.plugin_id, label: tr('plugins.missing', { id: selected.plugin_id }) }] : []), ...installed.filter((item) => item.manifest.capabilities.includes(slot)).map((item) => ({ value: item.manifest.id, label: item.manifest.name }))] }} onchange={(id) => select(slot, id)} />
    {#if plugin}
      <span class="precision">{tr(plugin.manifest.image_format === 'png8' ? 'plugins.png8' : 'plugins.png16')}</span>
      {#if Object.keys(plugin.manifest.parameters || {}).length}
        <details>
          <summary>{tr('plugins.advanced')}</summary>
          <PluginParameters manifest={plugin.manifest} values={selected.parameters} onchange={(key, value) => parameter(slot, key, value)} {tr} />
        </details>
      {/if}
    {/if}
  {/each}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
{/if}
<PluginAuthorization bind:this={authorization} {tr} />

<style>
  .plugin-fields { display: grid; gap: var(--space-sm); }
  .precision { color: var(--text-muted); font-size: var(--fs-2xs); }
  /* 24 px tall to press (WCAG 2.5.8); the negative margins give the padding back. */
  details[open] { display: grid; gap: var(--space-sm); }
  summary {
    margin: var(--hit-inset) 0;
    padding-block: var(--hit-pad);
    cursor: pointer;
    font-size: var(--fs-xs);
  }
  .error { color: var(--error); font-size: var(--fs-xs); }
</style>
