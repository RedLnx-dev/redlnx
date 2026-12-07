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
  import CloseButton from '../atoms/CloseButton.svelte';
  import { t } from '../lib/library-bridge.js';
  import {
    cancelMissingScan,
    dismissMissingBanner,
    hasMissing,
    missingScan,
  } from '../lib/library/library-missing.svelte.js';

  let { onreview } = $props();

  const visible = $derived(missingScan.running || hasMissing());
  const percent = $derived(
    missingScan.total > 0 ? Math.min(100, (missingScan.checked / missingScan.total) * 100) : 0,
  );
  const aside = $derived(
    [
      missingScan.phase === 'cancelled' &&
        t('catalog.missingScanPartial', { checked: missingScan.checked, total: missingScan.total }),
      missingScan.offline > 0 && t('catalog.missingScanOffline', { count: missingScan.offline }),
      missingScan.unreachable > 0 &&
        t('catalog.missingScanUnreachable', { count: missingScan.unreachable }),
      missingScan.lastChecked &&
        t('catalog.missingCheckedAt', { date: new Date(missingScan.lastChecked).toLocaleString() }),
    ]
      .filter(Boolean)
      .join(', '),
  );
</script>

{#if visible}
  <div class="missing-strip" class:scanning={missingScan.running} role="status">
    {#if missingScan.running}
      <span class="missing-title">{t('catalog.missingScanRunning')}</span>
      <span class="missing-count">
        {t('catalog.missingScanCounts', { checked: missingScan.checked, total: missingScan.total })}
      </span>
      <div class="missing-bar" role="progressbar" aria-valuenow={Math.round(percent)}>
        <span style:width={percent + '%'}></span>
      </div>
      <Button variant="ghost" size="sm" onclick={cancelMissingScan}>
        {t('catalog.missingScanCancel')}
      </Button>
    {:else}
      <span class="missing-dot" aria-hidden="true"></span>
      <span class="missing-title">{t('catalog.missingBannerTitle', { count: missingScan.missing })}</span>
      {#if aside}<span class="missing-count">{aside}</span>{/if}
      <span class="missing-spacer"></span>
      <Button variant="secondary" size="sm" onclick={onreview}>
        {t('catalog.missingBannerAction')}
      </Button>
      <CloseButton label={t('catalog.missingBannerDismiss')} onclick={dismissMissingBanner} />
    {/if}
  </div>
{/if}

<style>
  .missing-strip {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    min-width: 0;
    margin: 0 var(--space-sm) var(--space-xs);
    padding: var(--space-3xs) var(--space-xs) var(--space-3xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    font-family: var(--mono);
  }

  .missing-dot {
    flex: none;
    width: var(--space-2xs);
    height: var(--space-2xs);
    border-radius: var(--radius-pill);
    background: var(--warning);
  }

  .missing-title {
    flex: none;
    color: var(--text-bright);
    font: 700 var(--fs-xs) / 1.2 var(--mono);
  }

  .missing-count {
    min-width: 0;
    overflow: hidden;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .missing-spacer {
    flex: 1;
  }

  .missing-bar {
    flex: 1;
    height: var(--space-3xs);
    overflow: hidden;
    border-radius: var(--radius-pill);
    background: var(--bg-input);
  }

  .missing-bar span {
    display: block;
    height: 100%;
    background: var(--primary);
    transition: width var(--dur-base) linear;
  }
</style>
