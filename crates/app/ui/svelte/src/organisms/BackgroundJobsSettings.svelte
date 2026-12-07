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
  import {
    invoke,
    JOB_POLICY_MODES,
    formatJobStage,
    jobPolicyMode,
    withJobPolicyMode,
  } from '../lib/settings-bridge.js';

  let { label } = $props();
  let policies = $state([]);
  let loading = $state(true);
  let error = $state('');
  let savingStages = $state([]);

  async function loadPolicies() {
    loading = true;
    error = '';
    try {
      policies = await invoke('job_policy_list');
    } catch (reason) {
      error = label('settings.backgroundJobsLoadError', { error: String(reason) });
    } finally {
      loading = false;
    }
  }

  async function setMode(policy, mode) {
    const next = withJobPolicyMode(policy, mode);
    policies = policies.map((item) => item.stage === policy.stage ? next : item);
    savingStages = [...savingStages, policy.stage];
    error = '';
    try {
      await invoke('job_policy_set', { policy: next });
    } catch (reason) {
      policies = policies.map((item) => item.stage === policy.stage ? policy : item);
      error = label('settings.backgroundJobsSaveError', { error: String(reason) });
    } finally {
      savingStages = savingStages.filter((stage) => stage !== policy.stage);
    }
  }

  onMount(loadPolicies);
</script>

{#if loading}
  <p class="panel-state" aria-live="polite">{label('settings.backgroundJobsLoading')}</p>
{:else}
  {#if error}
    <div class="panel-error" role="alert">
      <span>{error}</span>
      {#if policies.length === 0}
        <button type="button" class="btn-ghost btn-small" onclick={loadPolicies}>{label('settings.backgroundJobsRetry')}</button>
      {/if}
    </div>
  {/if}
  {#each policies as policy (policy.stage)}
    <div class="setting-row">
      <div>
        <b>{formatJobStage(policy.stage)}</b>
      </div>
      <select
        class="kit-select setting-select"
        value={jobPolicyMode(policy)}
        disabled={savingStages.includes(policy.stage)}
        onchange={(event) => setMode(policy, event.currentTarget.value)}
      >
        {#each JOB_POLICY_MODES as mode (mode)}
          <option value={mode}>{label(`settings.backgroundJobsMode${mode[0].toUpperCase()}${mode.slice(1)}`)}</option>
        {/each}
      </select>
    </div>
  {/each}
{/if}

<style>
  .panel-state,
  .panel-error {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
  .panel-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    color: var(--error);
  }
</style>
