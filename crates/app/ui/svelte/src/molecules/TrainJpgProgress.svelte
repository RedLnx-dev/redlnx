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
  import { cancelProfiling, onProfilingProgress, t } from '../lib/train-bridge.js';

  let { error = '' } = $props();

  let processed = $state(0);
  let total = $state(0);
  let file = $state('');
  let pct = $state(0);

  $effect(() =>
    onProfilingProgress((payload) => {
      if (payload.phase !== 'look') return;
      processed = payload.processed || 0;
      total = payload.total || 0;
      file = payload.current_file || '';
      pct = Math.round(payload.percentage || 0);
    }),
  );
</script>

<section class="surface-panel">
  <p class="panel-title">{t('train.jpgRunning')}</p>
  <p class="line">{t('train.jpgRunningFile', { processed, total, file })}</p>
  <div class="progress"><i style="width:{pct}%"></i></div>
  {#if error}
    <p class="error">{error}</p>
  {/if}
  <div class="actions">
    <button type="button" class="btn-ghost" onclick={cancelProfiling}>{t('common.cancel')}</button>
  </div>
</section>

<style>
  .surface-panel {
    display: grid;
    gap: var(--space-sm);
    padding: var(--space-md);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .panel-title {
    margin: 0;
    color: var(--primary);
    font-size: var(--fs-sm);
    font-weight: 700;
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .line {
    margin: 0;
    overflow: hidden;
    color: var(--text);
    font-family: var(--mono);
    font-size: var(--fs-xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .progress {
    height: 4px;
    background: var(--bg-input);
  }
  .progress i {
    display: block;
    height: 100%;
    background: var(--primary);
  }
  .error {
    margin: 0;
    color: var(--error);
    font-size: var(--fs-xs);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
  }
</style>
