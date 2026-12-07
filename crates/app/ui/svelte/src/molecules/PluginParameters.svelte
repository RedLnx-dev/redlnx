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
  import Input from '../atoms/Input.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import Dropdown from '../Dropdown.svelte';
  let { manifest, values = {}, onchange, tr } = $props();
  const label = (key, spec) => manifest.id === 'realesrgan-ncnn' ? tr(`plugins.parameter_${key}`) : spec.label;
</script>

<div class="parameters">
  {#each Object.entries(manifest.parameters || {}) as [key, spec] (key)}
    {@const value = values[key] ?? spec.default}
    {#if spec.type === 'number'}
      <Input label={label(key, spec)} type="number" {value} min={spec.min} max={spec.max} step={spec.step} disabled={spec.min === spec.max} onchange={(event) => onchange(key, Number(event.currentTarget.value))} />
    {:else if spec.type === 'boolean'}
      <Checkbox label={label(key, spec)} checked={value} onchange={(event) => onchange(key, event.currentTarget.checked)} />
    {:else if spec.type === 'choice'}
      <div class="choice">
        <span>{label(key, spec)}</span>
        <Dropdown showLabel={false} {value} spec={{ labelKey: 'plugins.parameters', options: spec.choices.map((choice) => ({ value: choice, label: choice })) }} onchange={(value) => onchange(key, value)} />
      </div>
    {/if}
  {/each}
</div>

<style>
  .parameters { display: grid; gap: var(--space-sm); }
  .choice { display: grid; grid-template-columns: 1fr 1fr; align-items: center; gap: var(--space-sm); color: var(--text-muted); font-size: var(--fs-xs); }
</style>
