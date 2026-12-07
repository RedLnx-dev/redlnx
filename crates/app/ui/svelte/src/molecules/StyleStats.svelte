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
  import StatBar from '../atoms/StatBar.svelte';
  import Subsection from '../Subsection.svelte';
  import TabStrip from '../TabStrip.svelte';
  import ShootingMatch from './ShootingMatch.svelte';
  import MotionOverlay from '../motion/MotionOverlay.svelte';
  import { presets } from '../motion/presets.js';
  import { computeToneBars, t } from '../lib/styles-bridge.js';

  // Styles, Stats: the style's tone fingerprint, clean full-width tone bars
  // (without ambiguous per-row badges), shooting habits and learned masks.
  let { style, detail = null, isPersonal = false, editable = false, onedit = null } = $props();

  const APPLIED_MASKS = new Set(['Sky', 'Subject', 'Background']);
  const LIGHT_LEVERS = new Set(['exposure', 'highlights', 'shadows']);

  let viewMode = $state('now');

  const hasEdit = $derived.by(() => {
    const edit = style?.photographer_edit;
    if (!edit) return false;
    return Object.entries(edit).some(([key, value]) => key !== 'camera_profile' && Math.abs(Number(value || 0)) > 0.001);
  });

  const viewTabs = $derived([
    { key: 'now', label: t('styles.statsNow') },
    { key: 'trained', label: t('styles.statsTrainedMode') },
  ]);

  const effectivePreview = $derived.by(() => {
    const base = { ...(detail?.adjustment_preview || style?.adjustment_preview || {}) };
    if (viewMode === 'trained' || !style?.photographer_edit) return base;
    for (const [key, delta] of Object.entries(style.photographer_edit)) {
      if (key === 'camera_profile' || key === 'temperature' || key === 'tint') continue;
      const num = Number(delta || 0);
      if (Number.isFinite(num) && num !== 0) base[key] = Number(base[key] || 0) + num;
    }
    return base;
  });

  const baseBars = $derived(computeToneBars(detail?.adjustment_preview || style?.adjustment_preview || {}));
  const bars = $derived(computeToneBars(effectivePreview));
  const visibleBars = $derived(isPersonal ? bars.filter((bar) => !LIGHT_LEVERS.has(bar.key)) : bars);
  const ranges = $derived(detail?.lever_ranges || style?.lever_ranges || {});

  // A tenth smaller than the preset, so the axis labels keep clear of the card's edge.
  // In Now mode with edits present, draw the trained baseline transparently underneath.
  const radar = $derived({
    ...presets.fingerprint.settings,
    scale: 104,
    values: bars.map((bar) => bar.level / 100),
    ghostValues: viewMode === 'now' && hasEdit ? baseBars.map((bar) => bar.level / 100) : undefined,
    labels: bars.map((bar) => bar.code),
  });

  const shooting = $derived.by(() => {
    const summary = detail?.shooting_summary || style?.shooting_summary;
    if (!summary) return null;
    const wide = Math.round(summary.wide_pct || 0);
    const tele = Math.round(summary.tele_pct || 0);
    const normal = Math.max(0, 100 - wide - tele);
    const high = Math.round(summary.high_iso_pct || 0);
    const low = Math.max(0, 100 - high);
    const strong = (pct, ...others) => (others.every((other) => pct >= other) ? 'strong' : undefined);
    return {
      rows: [
        {
          label: t('styles.statsFocal'),
          segments: [
            { label: `${t('styles.statsWide')} ${wide}%`, pct: wide, tone: strong(wide, normal, tele) },
            { label: `${t('styles.statsNormal')} ${normal}%`, pct: normal, tone: strong(normal, wide, tele) },
            { label: `${t('styles.statsTele')} ${tele}%`, pct: tele, tone: strong(tele, wide, normal) },
          ].filter((segment) => segment.pct > 0),
        },
        {
          label: t('styles.statsIso'),
          segments: [
            { label: `${t('styles.statsLowIso')} ${low}%`, pct: low, tone: strong(low, high) },
            { label: `${t('styles.statsHighIso')} ${high}%`, pct: high, tone: strong(high, low) },
          ].filter((segment) => segment.pct > 0),
        },
      ],
      summary: [
        summary.median_iso ? `ISO ${summary.median_iso}` : null,
        summary.median_aperture ? `f/${summary.median_aperture.toFixed(1)}` : null,
        summary.median_focal ? `${Math.round(summary.median_focal)}mm` : null,
      ]
        .filter(Boolean)
        .join(', '),
    };
  });

  const masks = $derived(
    (detail?.mask_patterns || []).filter((mask) => mask.enabled && APPLIED_MASKS.has(mask.mask_type)),
  );

  function rangeHint(key) {
    const r = ranges?.[key];
    if (!r || !Number.isFinite(r.lower) || !Number.isFinite(r.upper)) return '';
    const fmt = (v) => (key === 'exposure' ? Number(v).toFixed(2) : String(Math.round(v)));
    return `${fmt(r.lower)} .. ${fmt(r.upper)}`;
  }
</script>

<div class="style-stats">
  <figure class="stats-block stats-radar" aria-label={t('styles.statsTone')}>
    <header class="stats-head">
      <h4>{t('styles.statsTone')}</h4>
      {#if hasEdit}
        <div class="stats-tabs">
          <TabStrip tabs={viewTabs} active={viewMode} onselect={(key) => (viewMode = key)} />
        </div>
      {/if}
    </header>
    <div class="stats-radar-stage">
      <MotionOverlay effect={presets.fingerprint.effectId} settings={radar} />
    </div>
  </figure>

  <section class="stats-block stats-side">
    <header class="stats-head">
      <h4>{isPersonal ? t('styles.statsLookGroup') : t('styles.statsBalanceRange')}</h4>
      {#if editable && onedit}
        <Button size="sm" variant="secondary" onclick={onedit}>
          <svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true">
            <path d="M2 4h2.6M7.4 4H14M2 8h6.6M11.4 8H14M2 12h1.6M6.4 12H14" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
            <circle cx="6" cy="4" r="1.4" fill="none" stroke="currentColor" stroke-width="1.3" />
            <circle cx="10" cy="8" r="1.4" fill="none" stroke="currentColor" stroke-width="1.3" />
            <circle cx="5" cy="12" r="1.4" fill="none" stroke="currentColor" stroke-width="1.3" />
          </svg>
          <span>{t('styles.tuneByHand')}</span>
        </Button>
      {/if}
    </header>

    <div class="stats-bars">
      {#each visibleBars as bar (bar.key)}
        {@const hint = rangeHint(bar.key)}
        <div class="stats-bar-row" title={hint ? `${t(`manualEdit.masks.adjustments.${bar.key}`)}: ${hint}` : undefined}>
          <StatBar
            variant="bar"
            label={t(`manualEdit.masks.adjustments.${bar.key}`)}
            value={(bar.level - 50) * 2}
            format={() => bar.value}
          />
        </div>
      {/each}
    </div>

    {#if isPersonal}
      <div class="stats-classic-note">
        <Subsection labelKey="styles.editToneSection">
          {#snippet trailing()}
            <span class="stats-tile-tag">{t('styles.classicAuto')}</span>
          {/snippet}
        </Subsection>
        <p>{t('styles.statsLightClassicNote')}</p>
      </div>
    {/if}

    {#if shooting}
      <ShootingMatch variant="c" title={t('styles.statsShooting')} rows={shooting.rows} summary={shooting.summary || null} />
    {/if}
    {#if masks.length}
      <h4>{t('styles.statsMasks')}</h4>
      <ul class="stats-list">
        {#each masks as mask (mask.mask_type)}
          <li><span>{mask.mask_type}</span><em>{Math.round(mask.usage_pct || 0)}%</em></li>
        {/each}
      </ul>
    {/if}
  </section>
</div>

<style>
  /* Two columns under the hero, sized to the room left on a 1080p screen: the
     radar, then its sliders with the shooting habits under them. */
  .style-stats {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    flex: 1;
    gap: var(--space-md);
    min-height: calc(var(--space-xl) * 9);
  }

  .stats-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
  }

  .stats-tabs {
    min-width: calc(var(--space-xl) * 4.5);
  }

  .stats-side {
    gap: var(--space-md);
    min-height: 0;
    overflow-y: auto;
  }

  /* The shooting table joins the bars' card: no frame or fill of its own. */
  .stats-side :global(.match.c),
  .stats-side :global(.match.c caption) {
    border: 0;
    background: none;
  }

  .stats-side :global(.match.c) {
    margin-top: var(--space-sm);
  }

  .stats-side :global(.match.c caption) {
    padding: 0 0 var(--space-sm);
  }

  .stats-side :global(.match.c th),
  .stats-side :global(.match.c td) {
    padding: var(--space-sm) var(--space-xs) var(--space-sm) 0;
  }

  .stats-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    padding: var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }

  .stats-block h4 {
    margin: 0;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .stats-radar {
    margin: 0;
  }

  .stats-radar-stage {
    position: relative;
    flex: 1;
    min-height: calc(var(--space-xl) * 8);
  }

  .stats-bars {
    display: grid;
    gap: var(--space-xs);
  }

  .stats-bar-row {
    min-width: 0;
  }

  .stats-classic-note {
    display: grid;
    gap: var(--space-2xs);
    padding-top: var(--space-sm);
    border-top: 1px solid var(--border);
  }

  .stats-classic-note p {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .stats-tile-tag {
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
    color: var(--text);
    font: 600 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }

  .stats-list {
    display: grid;
    gap: var(--space-3xs);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .stats-list li {
    display: flex;
    justify-content: space-between;
    gap: var(--space-sm);
    color: var(--text);
    font: var(--fs-xs) / 1.4 var(--mono);
  }

  .stats-list em {
    color: var(--text-muted);
    font-style: normal;
    font-variant-numeric: tabular-nums;
  }

  @media (max-width: 64rem) {
    .style-stats {
      grid-template-columns: 1fr;
    }

    .stats-radar-stage {
      aspect-ratio: 1;
    }
  }
</style>
