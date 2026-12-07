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
  import { manualEditStore, manualEdit } from './lib/store-bridge.js';
  import { lrSeamReport } from '../../features/manual-edit/api.js';
  import { t } from './lib/i18n.js';

  const active = $derived(!!$manualEditStore.lrSeamV1);
  const hasPhoto = $derived(!!$manualEditStore.adjustments);

  let report = $state(null);
  let open = $state(false);

  $effect(() => {
    if (!active || !$manualEditStore.adjustments) {
      report = null;
      return;
    }
    let alive = true;
    lrSeamReport($manualEditStore.adjustments)
      .then((r) => {
        if (alive) report = r;
      })
      .catch(() => {
        if (alive) report = null;
      });
    return () => {
      alive = false;
    };
  });

  const shownLevers = $derived(
    (report?.levers || []).filter((l) => l.input !== 0 || l.clamped),
  );

  function classLabel(token) {
    if (token === 'translated') return t('manualEdit.lrSeam.classTranslated');
    if (token === 'approximate') return t('manualEdit.lrSeam.classApproximate');
    return t('manualEdit.lrSeam.classPassthrough');
  }
</script>

<div class="lrseam">
  <button
    class="btn-ghost btn-small"
    class:lrseam-active={active}
    type="button"
    disabled={!hasPhoto}
    onclick={() => manualEdit.setLrSeamV1(!active)}
  >
    {active ? t('manualEdit.lrSeam.on') : t('manualEdit.lrSeam.off')}
  </button>
  {#if active && report}
    <button class="btn-ghost btn-small" type="button" onclick={() => (open = !open)}>
      {t('manualEdit.lrSeam.details')}
    </button>
  {/if}
  {#if active && report && open}
    <div class="lrseam-report">
      {#if report.abstained}
        <span class="lrseam-row">{t('manualEdit.lrSeam.abstained')}</span>
      {:else if shownLevers.length === 0}
        <span class="lrseam-row">{t('manualEdit.lrSeam.neutral')}</span>
      {:else}
        {#each shownLevers as lever (lever.lever)}
          <span class="lrseam-row">
            <b>{lever.lever}</b>
            {classLabel(lever.class)}
            {#if lever.applied}
              {Math.round(lever.input * 100) / 100} &gt; {Math.round(lever.output * 100) / 100}{#if lever.clamped},{/if}
            {/if}
            {#if lever.clamped}
              {t('manualEdit.lrSeam.clamped')}
            {/if}
          </span>
        {/each}
      {/if}
    </div>
  {/if}
</div>

<style>
  .lrseam {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
  }
  .lrseam-active {
    color: var(--primary);
    border-color: var(--primary);
  }
  .lrseam-report {
    position: absolute;
    top: 100%;
    right: 0;
    z-index: 30;
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    min-width: 240px;
    margin-top: var(--space-3xs);
    padding: var(--space-xs);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .lrseam-row {
    font-size: var(--fs-2xs);
    color: var(--text-muted);
  }
  .lrseam-row b {
    color: var(--text);
    text-transform: capitalize;
  }
</style>
