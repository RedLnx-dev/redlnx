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
  import EditDialog from '../molecules/EditDialog.svelte';
  import Button from '../atoms/Button.svelte';
  import AlertMark from '../atoms/AlertMark.svelte';
  import {
    invoke,
    listen,
    showToast,
    setFooterStatus,
    engineStatus,
    engineDisplayName,
    formatInstallProgress,
    isLinuxSystem,
    linuxVulkanPackageHint,
    t,
  } from '../lib/settings-bridge.js';
  import { announceDownload } from '../lib/jobs-store.svelte.js';
  import { offerRuntimeRestart } from '../lib/system-check.svelte.js';

  let { systemInfo = {}, runtimeStatus = {}, onChanged } = $props();

  let lang = $state(document.documentElement.lang || 'en');
  $effect(() => {
    const obs = new MutationObserver(() => { lang = document.documentElement.lang || 'en'; });
    obs.observe(document.documentElement, { attributes: true, attributeFilter: ['lang'] });
    return () => obs.disconnect();
  });
  const tr = (key, params) => { void lang; return t(key, params); };

  let setupEngine = $state(null);
  let busyEngine = $state(null);
  let installProgress = $state(null);
  // The last failed install, kept in the panel until the next attempt.
  let installError = $state('');

  // The same restart offer as the System Check's installs: a toast kept until
  // acted on or dismissed.
  export function offerRestart() {
    setupEngine = null;
    offerRuntimeRestart();
  }

  export function openSetup(engine) {
    setupEngine = engine;
  }
  function closeSetup() {
    setupEngine = null;
  }

  const busy = $derived(busyEngine !== null);

  const setupTitle = $derived.by(() => {
    void lang;
    if (setupEngine === 'cuda') return t('settings.runtimeCudaTitle');
    if (setupEngine === 'vulkan') return t('settings.runtimeVulkanTitle');
    if (setupEngine === 'directml') return t('settings.runtimeDirectmlTitle');
    return '';
  });
  const setupBody = $derived.by(() => {
    void lang;
    if (setupEngine === 'cuda') return t('settings.runtimeCudaBody');
    if (setupEngine === 'vulkan') return t('settings.runtimeVulkanBody');
    if (setupEngine === 'directml') return t('settings.runtimeDirectmlBody');
    return '';
  });
  const setupStatus = $derived.by(() => {
    void lang;
    return setupEngine ? engineStatus(setupEngine, runtimeStatus) : null;
  });
  const setupStatusLine = $derived.by(() => {
    void lang;
    if (!setupEngine) return '';
    if (setupStatus?.ready || ['restart', 'installed', 'damaged'].includes(setupStatus?.tone)) return setupStatus.label;
    if (setupEngine === 'cuda') return t('settings.runtimeCudaMissing');
    if (setupEngine === 'vulkan') return t('settings.runtimeVulkanMissing');
    if (setupEngine === 'directml') return t('settings.runtimeDirectmlMissing');
    return setupStatus?.label || '';
  });
  const setupRejectReason = $derived.by(() => {
    void lang;
    return setupStatus?.reason ? t('settings.runtimeRejectReason', { reason: setupStatus.reason }) : '';
  });
  const setupActionLabel = $derived.by(() => {
    void lang;
    if (setupEngine === 'cuda') {
      return setupStatus?.tone === 'absent' ? t('settings.downloadCudaRuntime') : t('settings.repairCudaRuntime');
    }
    if (setupEngine === 'directml') return t('settings.downloadDirectmlRuntime');
    return setupStatus?.tone === 'absent'
      ? t('settings.installVulkanRuntime')
      : t('settings.repairVulkanRuntime');
  });
  // TensorRT-RTX rides on CUDA: its state and its install live in CUDA's
  // panel, wherever the status lists it for this machine.
  const PLUGIN = 'tensorrt-rtx';
  const pluginEntry = $derived(
    setupEngine === 'cuda' ? runtimeStatus.engines?.find((entry) => entry.engine === PLUGIN) : null,
  );
  const pluginStatus = $derived.by(() => {
    void lang;
    return pluginEntry ? engineStatus(PLUGIN, runtimeStatus) : null;
  });
  // Offered whenever its files are not all on disk, whatever the core said.
  const pluginInstallable = $derived(Boolean(pluginEntry) && !pluginEntry.installed && !pluginEntry.pendingRestart);
  const pluginActionLabel = $derived.by(() => {
    void lang;
    return pluginStatus?.tone === 'damaged' ? t('settings.repairTensorRtRuntime') : t('settings.installTensorRtRuntime');
  });
  const showLinuxHint = $derived(setupEngine === 'vulkan' && isLinuxSystem(systemInfo));
  const showProgress = $derived(busy && (busyEngine === PLUGIN ? 'cuda' : busyEngine) === setupEngine);
  const determinatePct = $derived(installProgress && !installProgress.indeterminate ? installProgress.pct : null);

  const INSTALL_COMMANDS = {
    cuda: 'download_cuda_runtime',
    vulkan: 'setup_acceleration_runtime',
    directml: 'download_directml_runtime',
    'tensorrt-rtx': 'download_tensorrt_rtx_runtime',
  };

  function runSetupAction() {
    return installRuntime(setupEngine);
  }

  async function installRuntime(engine) {
    const command = INSTALL_COMMANDS[engine];
    if (!command) return;
    busyEngine = engine;
    installError = '';
    installProgress = { pct: 0, artifact: '', packageIndex: 0, packageCount: 0, indeterminate: true };
    setFooterStatus(t('settings.installingRuntime'), 'working', { indeterminate: true });
    announceDownload('settings.installingRuntime');
    let unlisten = null;
    try {
      try {
        unlisten = await listen('runtime-install-progress', (event) => {
          const next = formatInstallProgress(event.payload);
          installProgress = next;
          setFooterStatus(
            next.text ? `${t('settings.installingRuntime')} - ${next.text}` : t('settings.installingRuntime'),
            'working',
            { progress: next.pct, indeterminate: next.indeterminate },
          );
        });
      } catch (_) {
        void 0;
      }
      const result = await invoke(command);
      showToast(
        result?.stagedFiles > 0
          ? t('settings.runtimeInstalledCount', { count: result.stagedFiles })
          : t('settings.runtimeDownloadComplete'),
        'success',
      );
      setFooterStatus(t('settings.installed'), 'success', { autoResetMs: 4000 });
      onChanged?.();
      offerRestart();
    } catch (error) {
      installError = String(error);
      showToast(installError, 'error', { persistent: true });
      setFooterStatus(t('settings.runtimeSetupFailed'), 'error', { autoResetMs: 4000 });
    } finally {
      if (unlisten) unlisten();
      announceDownload(null);
      installProgress = null;
      busyEngine = null;
    }
  }
</script>

{#snippet stateLine(name, status, text)}
  <p class="status-line">
    {#if status?.ready}
      <svg class="state-mark ok" viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8.5l3 3 6-7" /></svg>
    {:else}
      <span class="state-mark" class:bad={status?.tone === 'rejected' || status?.tone === 'damaged'}><AlertMark size={16} /></span>
    {/if}
    <span>{name}, {text}</span>
  </p>
{/snippet}

<EditDialog
  open={!!setupEngine}
  title={setupTitle}
  onclose={closeSetup}
>
  {#if setupEngine}
    {@render stateLine(engineDisplayName(setupEngine, systemInfo), setupStatus, setupStatusLine)}
    {#if setupRejectReason}
      <p class="hint">{setupRejectReason}</p>
    {/if}
    {#if pluginStatus}
      {@render stateLine('TensorRT-RTX', pluginStatus, pluginStatus.label)}
      {#if pluginStatus.reason}
        <p class="hint">{tr('settings.runtimeRejectReason', { reason: pluginStatus.reason })}</p>
      {/if}
    {/if}
    <p class="body-copy">{setupBody}</p>
    {#if showLinuxHint}
      <p class="hint">{linuxVulkanPackageHint()}</p>
    {/if}
    {#if showProgress}
      <div class="progress-block">
        <div class="progress" class:indeterminate={determinatePct === null}>
          <i style={determinatePct === null ? '' : `width:${determinatePct}%`}></i>
        </div>
        {#if installProgress}
          <p class="progress-text">{installProgress.phase} {installProgress.text || installProgress.artifact} [{installProgress.packageIndex}/{installProgress.packageCount}]</p>
        {/if}
      </div>
    {/if}
    {#if installError && !busy}
      <p class="hint failed" role="alert">{installError}</p>
    {/if}
  {/if}
  {#snippet footer()}
    {#if pluginInstallable}
      <Button size="sm" disabled={busy} onclick={() => installRuntime(PLUGIN)}>{pluginActionLabel}</Button>
    {/if}
    <Button variant="primary" size="sm" disabled={busy} onclick={runSetupAction}>{setupActionLabel}</Button>
  {/snippet}
</EditDialog>

<style>
  .status-line {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    margin: 0;
    color: var(--text-bright);
    font-size: var(--fs-sm);
  }
  .state-mark {
    flex: none;
    color: var(--warning);
  }
  .state-mark.bad {
    color: var(--error);
  }
  svg.state-mark {
    width: 16px;
    height: 16px;
    fill: none;
    stroke: var(--success);
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .body-copy {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-sm);
    line-height: 1.5;
  }
  .hint {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  .hint.failed {
    color: var(--error);
  }
  .progress-block {
    display: grid;
    gap: var(--space-2xs);
  }
  .progress {
    height: 4px;
    overflow: hidden;
    background: var(--bg-input);
  }
  .progress i {
    display: block;
    height: 100%;
    background: var(--primary);
  }
  .progress.indeterminate i {
    width: 40%;
    animation: accel-indeterminate 1.1s var(--ease-in-out) var(--loop);
  }
  .progress-text {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    font-family: var(--mono);
  }
  @keyframes accel-indeterminate {
    from { transform: translateX(-110%); }
    to { transform: translateX(260%); }
  }
</style>
