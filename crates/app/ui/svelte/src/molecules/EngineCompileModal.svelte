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
  import DenoiseAnimation from '../atoms/DenoiseAnimation.svelte';
  import EditDialog from './EditDialog.svelte';
  import { jobsStore } from '../lib/jobs-store.svelte.js';
  import { OPEN_ENGINE_COMPILE_EVENT, compileElapsedLabel, compileModelLabel } from '../lib/engine-compile.js';
  import { t } from '../lib/i18n.js';

  // A compilation that ends sooner than this is not worth a dialog.
  const SHOW_AFTER_MS = 1500;

  const compile = $derived(jobsStore.engineCompile);
  let lasted = $state(false);
  // Shown when a mask starts waiting on its engine, or when the user opens it
  // from System status. A pass nobody waits on (at rest, a denoise batch's)
  // stays in the status bar and System status. Closed by any means, the
  // compilation goes on in the background.
  let shown = $state(false);
  let startedAt = $state(0);
  let now = $state(0);
  let previous = null;
  let timer = null;

  $effect(() => {
    const current = compile;
    const before = previous;
    previous = current;
    if (!current) {
      clearTimeout(timer);
      lasted = false;
      shown = false;
      return;
    }
    if (!before) {
      // A window that comes up mid-pass counts from the pass's start.
      const elapsed = Math.max(0, Number(current.elapsedMs) || 0);
      startedAt = Date.now() - elapsed;
      now = Date.now();
      timer = setTimeout(() => { lasted = true; }, Math.max(0, SHOW_AFTER_MS - elapsed));
    }
    if (current.blocking && !before?.blocking) shown = true;
  });

  const open = $derived(Boolean(compile) && lasted && shown);

  $effect(() => {
    if (!open) return;
    const tick = setInterval(() => { now = Date.now(); }, 1000);
    return () => clearInterval(tick);
  });

  $effect(() => {
    const reopen = () => {
      if (!compile) return;
      shown = true;
      lasted = true;
    };
    window.addEventListener(OPEN_ENGINE_COMPILE_EVENT, reopen);
    return () => window.removeEventListener(OPEN_ENGINE_COMPILE_EVENT, reopen);
  });

  const total = $derived(compile?.total || 0);
  const done = $derived(Math.min(total, compile?.done || 0));
  const elapsed = $derived(Math.max(0, Math.round((now - startedAt) / 1000)));

  function dismiss() {
    shown = false;
  }
</script>

{#snippet background()}
  <Button variant="secondary" onclick={dismiss}>{t('catalog.transferBackground')}</Button>
{/snippet}

<EditDialog
  {open}
  medium
  title={t('jobs.engineCompile.title')}
  subtitle={t('jobs.engineCompile.oncePerUpdate')}
  onclose={dismiss}
  footer={background}
>
  <DenoiseAnimation>
    <p class="model">{compileModelLabel(compile?.consumer)}</p>
  </DenoiseAnimation>
  <div class="progress-meta">
    <p class="count">{t('jobs.engineCompile.count', { current: Math.min(total, done + 1), total })}</p>
    <p class="elapsed">{t('jobs.engineCompile.elapsed')}: <strong>{compileElapsedLabel(elapsed)}</strong></p>
  </div>
  {#if total > 1}
    <progress value={done} max={total} aria-label={t('jobs.engineCompile.title')}></progress>
  {:else}
    <progress aria-label={t('jobs.engineCompile.title')}></progress>
  {/if}
</EditDialog>

<style>
  .model {
    margin: 0;
    color: var(--text-bright);
    font: 600 var(--fs-md) / 1.3 var(--mono);
  }
  .count,
  .elapsed {
    margin: 0;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
  }
  .progress-meta {
    display: flex;
    justify-content: space-between;
    gap: var(--space-sm);
  }
  .elapsed strong { color: var(--text-bright); }
  @media (max-width: 540px) {
    .progress-meta { display: grid; }
  }
  progress {
    width: 100%;
    accent-color: var(--primary);
  }
</style>
