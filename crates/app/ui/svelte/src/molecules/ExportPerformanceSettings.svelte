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
  import { onMount } from 'svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import SettingLabel from './SettingLabel.svelte';
  import { invoke } from '../lib/settings-bridge.js';
  import { formatBytes } from '../lib/format-bytes.js';

  const SHARES = [50, 60, 70, 80, 90, 100];

  let { label, percent, onpercent } = $props();
  let config = $state({ gpuExport: true });
  let memory = $state(null);
  let gpuBusy = $state(false);
  let gpuError = $state('');

  const shares = $derived([...new Set([...SHARES, percent])].sort((a, b) => a - b));
  const share = (bytes) => (bytes == null ? '—' : formatBytes((bytes * percent) / 100));
  // No device figure means memory shared with the host (or not known yet): RAM only.
  const truth = $derived(
    !memory
      ? ''
      : memory.deviceBytes == null
        ? label('settings.memoryShareRam', { ram: share(memory.totalBytes) })
        : label('settings.memoryShareTruth', { ram: share(memory.totalBytes), gpu: share(memory.deviceBytes) }),
  );

  async function load() {
    try {
      const [stored, mem] = await Promise.all([
        invoke('export_perf_config_get'),
        invoke('export_perf_memory'),
      ]);
      config = { gpuExport: stored?.gpuExport !== false };
      memory = mem || null;
    } catch (reason) {
      gpuError = label('settings.exportPerfGpuError', { error: String(reason) });
    }
  }

  async function changeGpu(event) {
    const previous = config;
    config = { gpuExport: event.currentTarget.checked };
    gpuBusy = true;
    gpuError = '';
    try {
      const stored = await invoke('export_perf_config_set', { config });
      config = { gpuExport: stored?.gpuExport !== false };
    } catch (reason) {
      config = previous;
      gpuError = label('settings.exportPerfGpuError', { error: String(reason) });
    } finally {
      gpuBusy = false;
    }
  }

  onMount(load);
</script>

<div class="setting-row">
  <div>
    <SettingLabel label={label('settings.memoryShare')} help={label('settings.memoryShareHelp')} />
    <small>{truth}</small>
  </div>
  <select class="kit-select setting-select" value={percent} onchange={(e) => onpercent(Number(e.currentTarget.value))}>
    {#each shares as value (value)}
      <option {value}>{value}%</option>
    {/each}
  </select>
</div>

<div class="setting-row">
  <div>
    <b>{label('settings.exportPerfGpu')}</b>
    <small>{gpuError || label('settings.exportPerfGpuDesc')}</small>
  </div>
  <Checkbox checked={config.gpuExport} disabled={gpuBusy} onchange={changeGpu} />
</div>
