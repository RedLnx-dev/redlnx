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
  // Repair: every installed model file checked against its pin, a damaged or
  // half-downloaded one downloaded again, then the files this version no
  // longer reads, removed only on Remove.
  import { untrack } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import EditDialog from './EditDialog.svelte';
  import { formatBytes } from '../lib/format-bytes.js';
  import { dropStaleFaceVectors, staleFaces, staleFaceVectors } from '../lib/library/people.svelte.js';
  import { formatInstallProgress, invoke, listen, t } from '../lib/settings-bridge.js';

  let { open = false, label, onclose, onrepaired } = $props();

  let running = $state(false);
  let progress = $state(null);
  let report = $state(null);
  let error = $state('');
  let selected = $state([]);
  let removing = $state(false);
  let cleanup = $state(null);
  // The face vectors of another recognizer go with the unused files: nothing
  // reads them either.
  let staleChosen = $state(true);

  $effect(() => {
    if (open) untrack(() => void repair());
  });

  async function repair() {
    running = true;
    progress = null;
    report = null;
    cleanup = null;
    error = '';
    let unlisten = null;
    try {
      unlisten = await listen('runtime-install-progress', (event) => {
        progress = formatInstallProgress(event.payload);
      }).catch(() => null);
      report = await invoke('repair_models');
      selected = report.unused.map((file) => file.path);
      await staleFaceVectors();
      staleChosen = true;
      onrepaired?.();
    } catch (failure) {
      error = String(failure);
    } finally {
      if (unlisten) unlisten();
      running = false;
    }
  }

  async function removeSelected() {
    removing = true;
    error = '';
    try {
      if (selected.length) {
        cleanup = await invoke('remove_unused_models', { paths: selected });
        report = { ...report, unused: cleanup.unused };
        selected = [];
      }
      if (staleShown && staleChosen) await dropStaleFaceVectors();
    } catch (failure) {
      error = String(failure);
    } finally {
      removing = false;
    }
  }

  function toggle(path, checked) {
    selected = checked ? [...selected, path] : selected.filter((entry) => entry !== path);
  }

  const staleShown = $derived(staleFaces.found?.vectors > 0);
  const selectedBytes = $derived(
    (report?.unused ?? [])
      .filter((file) => selected.includes(file.path))
      .reduce((sum, file) => sum + file.bytes, 0) + (staleShown && staleChosen ? staleFaces.found.bytes : 0),
  );

  function cost(seconds) {
    return seconds < 60
      ? t('settings.repair.costSeconds', { seconds })
      : t('settings.repair.costMinutes', { minutes: Math.round(seconds / 60) });
  }

  function close() {
    if (!running && !removing) onclose?.();
  }
</script>

{#snippet footer()}
  <Button variant="ghost" disabled={running || removing} onclick={close}>{t('common.close')}</Button>
  {#if report?.restartRequired}
    <Button variant="primary" disabled={running || removing} onclick={() => invoke('restart_app')}>{t('settings.runtimeRestartNow')}</Button>
  {/if}
  {#if selected.length || (staleShown && staleChosen)}
    <Button variant="danger" disabled={running || removing} onclick={removeSelected}>
      {t('settings.repair.remove', { size: formatBytes(selectedBytes) })}
    </Button>
  {/if}
{/snippet}

<EditDialog
  {open}
  medium
  title={t('settings.repair.title')}
  onclose={close}
  {footer}
>
  {#if running}
    <p class="phase">
      {t(progress && progress.phase !== 'verify' ? 'settings.repair.downloading' : 'settings.repair.verifying')}
    </p>
    {#if progress?.text}<p class="detail">{progress.text}</p>{/if}
    {#if progress && !progress.indeterminate}
      <progress value={progress.pct} max="100" aria-label={t('settings.repair.title')}></progress>
    {:else}
      <progress aria-label={t('settings.repair.title')}></progress>
    {/if}
  {:else if report}
    <section>
      <h3>{t('settings.repair.checked')}</h3>
      <ul>
        {#each report.models as model (model.id)}
          <li>
            <span>{label(model.id)}</span>
            <span class="state {model.state}">{t(`settings.repair.state.${model.state}`)}</span>
            {#if model.error}<small class="error">{model.error}</small>{/if}
          </li>
        {/each}
      </ul>
    </section>
    {#if report.recompile.length}
      <section>
        <h3>{t('settings.repair.recompile')}</h3>
        <ul>
          {#each report.recompile as entry (entry.id)}
            <li>
              <span>{label(entry.id)}</span>
              {#if entry.seconds}<span class="state">{cost(entry.seconds)}</span>{/if}
            </li>
          {/each}
        </ul>
      </section>
    {/if}
    {#if report.restartRequired}
      <p class="detail">{t('settings.runtimeRestartBody')}</p>
    {/if}
    {#if report.reloadRecommended.length}
      <p class="detail">{t('settings.featureModelsReloadRecommended')}</p>
    {/if}
    {#if report.unused.length || staleShown}
      <section>
        <h3>{t('settings.repair.unused')}</h3>
        <ul>
          {#if staleShown}
            <li>
              <Checkbox
                label={t('catalog.statusStaleFaces')}
                checked={staleChosen}
                disabled={removing}
                onchange={(event) => (staleChosen = event.currentTarget.checked)}
              />
              <span class="state">
                {t('catalog.staleFacesValue', { count: staleFaces.found.vectors.toLocaleString(), size: formatBytes(staleFaces.found.bytes) })}
              </span>
            </li>
          {/if}
          {#each report.unused as file (file.path)}
            <li title={file.path}>
              <Checkbox
                label={file.name}
                checked={selected.includes(file.path)}
                disabled={removing}
                onchange={(event) => toggle(file.path, event.currentTarget.checked)}
              />
              <span class="state">{formatBytes(file.bytes)}</span>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
    {#if cleanup?.removed}
      <p class="detail">{t('settings.repair.removed', { count: cleanup.removed, size: formatBytes(cleanup.bytes) })}</p>
    {/if}
    {#each cleanup?.failed ?? [] as failure (failure)}
      <small class="error">{failure}</small>
    {/each}
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</EditDialog>

<style>
  section {
    display: grid;
    gap: var(--space-xs);
  }
  h3 {
    margin: 0;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    text-transform: uppercase;
  }
  ul {
    display: grid;
    gap: var(--space-2xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    color: var(--text-bright);
    font: var(--fs-xs) / 1.4 var(--mono);
  }
  .state {
    color: var(--text-muted);
  }
  .state.verified {
    color: var(--success);
  }
  .state.unmanaged,
  .state.failed,
  .error {
    color: var(--error);
  }
  .error {
    flex-basis: 100%;
    font: var(--fs-2xs) / 1.4 var(--mono);
  }
  .phase {
    margin: 0;
    color: var(--text-bright);
    font: 600 var(--fs-md) / 1.3 var(--mono);
  }
  .detail {
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.4 var(--mono);
  }
  progress {
    width: 100%;
    accent-color: var(--primary);
  }
</style>
