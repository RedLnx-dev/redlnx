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
  // What Skin Tone (or the skin match, through `request`) decides here, as the
  // operator decides it: Rust measures the selection and reports the verdict.
  // A refusal is a normal answer, not an error; only a failed request is one.
  import { manualEdit, manualEditStore } from '../lib/store-bridge.js';
  import { skinToneStatus } from '../../features/manual-edit/api.js';
  import { t } from '../lib/i18n.js';

  let {
    maskId,
    sampleId = null,
    request = skinToneStatus,
    keys = 'manualEdit.masks.skinTone.status',
  } = $props();

  const SETTLE_MS = 250;
  const WAITING_POLL_MS = 1000;

  let status = $state(null);
  let error = $state('');
  let serial = 0;

  // The verdict follows the edit, not the render's progress fields.
  const adjustments = $derived($manualEditStore?.adjustments);
  const photoPath = $derived($manualEditStore?.photoPath);
  const context = $derived(
    JSON.stringify([
      $manualEditStore?.lrSeamV1,
      $manualEditStore?.mood,
      $manualEditStore?.cropTool,
    ]),
  );

  $effect(() => {
    adjustments;
    photoPath;
    context;
    const state = manualEdit.getState();
    const id = maskId;
    const sample = sampleId;
    if (!state?.adjustments || !state.photoPath || !id) {
      status = null;
      return;
    }
    const ask = request;
    const current = ++serial;
    // Two minutes of waiting at most: a selection that never comes does not
    // keep asking; any change to the edit asks again.
    let polls = 120;
    let timer = setTimeout(function run() {
      ask(id, sample, state)
        .then((result) => {
          if (current !== serial) return;
          status = result;
          error = '';
          if (result?.status === 'waiting' && --polls > 0) timer = setTimeout(run, WAITING_POLL_MS);
        })
        .catch((reason) => {
          if (current !== serial) return;
          status = null;
          error = String(reason?.message ?? reason);
        });
    }, SETTLE_MS);
    return () => clearTimeout(timer);
  });

  const tone = $derived(
    error
      ? 'error'
      : status?.status === 'applied' || status?.status === 'limit'
        ? 'active'
        : status?.status === 'ready' || status?.status === 'neutral'
          ? 'ok'
          : 'idle',
  );
  const text = $derived(
    error
      ? t(`${keys}.error`, { reason: error })
      : status
        ? t(`${keys}.${status.status}`, {
            degrees: Math.abs(status.rotationDeg || status.fullRotationDeg || 0).toFixed(1),
          })
        : '',
  );
</script>

{#if text}
  <p class="skin-status" data-tone={tone} role="status">
    <span class="skin-status-dot" aria-hidden="true"></span>
    <span>{text}</span>
  </p>
{/if}

<style>
  .skin-status {
    display: flex;
    align-items: baseline;
    gap: var(--space-2xs);
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.4 var(--mono);
  }
  .skin-status-dot {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--border-light);
    transform: translateY(-1px);
  }
  .skin-status[data-tone='ok'] .skin-status-dot {
    background: var(--text-muted);
  }
  .skin-status[data-tone='active'] {
    color: var(--text);
  }
  .skin-status[data-tone='active'] .skin-status-dot {
    background: var(--success);
  }
  .skin-status[data-tone='error'] {
    color: var(--error);
  }
  .skin-status[data-tone='error'] .skin-status-dot {
    background: var(--error);
  }
</style>
