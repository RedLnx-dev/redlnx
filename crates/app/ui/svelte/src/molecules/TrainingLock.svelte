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
  import { portal } from '../lib/portal.js';
  import { coreStore, invoke, listen, pauseTraining, cancelTraining, t } from '../lib/train-bridge.js';

  // While a training runs the app is frozen: an edit then can stall the run on
  // a machine the training already holds whole. Only its pause and stop stay
  // usable. Every run counts (Train, a style refine), so the state is the
  // backend's training snapshot, not the Train page's. Frozen means no input,
  // not hidden: the page stays readable and scrolls, so clicks, keys and drags
  // are swallowed outside the training controls (`data-training-control`) and
  // the wheel is left alone.
  let snapshot = $state(null);
  const active = $derived(snapshot?.status === 'running' || snapshot?.status === 'paused');
  const paused = $derived(snapshot?.status === 'paused');
  const stepLabel = $derived.by(() => {
    const key = `train.deepProgress.step.${snapshot?.step || ''}`;
    return snapshot?.step && t(key) !== key ? t(key) : t('train.deepProgress.starting');
  });

  $effect(() => {
    let unlisten = null;
    let live = true;
    invoke('get_training_snapshot')
      .then((value) => live && (snapshot = value))
      .catch(() => {});
    listen?.('training-snapshot', (event) => (snapshot = event.payload))
      ?.then((stop) => (live ? (unlisten = stop) : stop()))
      .catch(() => {});
    return () => {
      live = false;
      unlisten?.();
    };
  });

  // The Train page shows its own pause and stop; the bar is for a run started
  // anywhere else (a refine from Styles).
  const showBar = $derived(active && !$coreStore.isTraining);
  const SWALLOWED = ['pointerdown', 'mousedown', 'click', 'dblclick', 'auxclick', 'contextmenu', 'keydown', 'dragstart', 'drop'];

  $effect(() => {
    if (!active) return;
    const swallow = (event) => {
      if (event.target instanceof Element && event.target.closest('[data-training-control]')) return;
      event.preventDefault();
      event.stopImmediatePropagation();
    };
    for (const type of SWALLOWED) window.addEventListener(type, swallow, true);
    return () => {
      for (const type of SWALLOWED) window.removeEventListener(type, swallow, true);
    };
  });

  // A Train started from the Train page keeps its own controls in step; a run
  // that page did not start is driven on the backend directly.
  function togglePause() {
    if ($coreStore.isTraining) pauseTraining();
    else void invoke(paused ? 'resume_xmp_profiling' : 'pause_xmp_profiling');
  }

  function stop() {
    if ($coreStore.isTraining) cancelTraining();
    else void invoke('cancel_xmp_profiling');
  }
</script>

{#if showBar}
  <div class="training-lock" use:portal>
    <div class="training-lock-panel" role="status" aria-labelledby="training-lock-step" data-training-control>
      <span id="training-lock-step" class="training-lock-step">{stepLabel}</span>
      <Button size="sm" onclick={togglePause}>
        {paused ? t('train.deepProgress.resume') : t('train.deepProgress.pause')}
      </Button>
      <Button size="sm" onclick={stop}>{t('train.deepProgress.cancel')}</Button>
    </div>
  </div>
{/if}

<style>
  .training-lock {
    position: fixed;
    inset: auto 0 0;
    z-index: calc(var(--z-modal) + 1);
    display: flex;
    justify-content: center;
    padding: var(--space-lg);
    pointer-events: none;
  }

  .training-lock-panel {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-xs) var(--space-sm);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: var(--modal-shadow);
  }

  .training-lock-step {
    color: var(--text-bright);
    font: var(--fs-sm) / 1.2 var(--mono);
  }
</style>
