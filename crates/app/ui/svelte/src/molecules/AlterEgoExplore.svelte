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
  import CoverPlaceholder from '../atoms/CoverPlaceholder.svelte';
  import GroupHead from '../atoms/GroupHead.svelte';
  import AlterEgoStage from './AlterEgoStage.svelte';
  import {
    formatGenreSummary,
    normalizedLightBand,
    sceneLabel,
    styleInSmartAuto,
    styleLearningMode,
    styleRecentSummary,
  } from '../lib/alter-ego-bridge.js';
  import StyleHeroCard from './StyleHeroCard.svelte';
  import { t } from '../lib/styles-bridge.js';

  // "Your Smart AlterEgo" overview: 3-lens 3D stage (Bars default, Ridge, Nebula)
  // paired with balanced style cards using navbar-style Auto / Learn pills.
  let {
    packs = [],
    learningCounts = {},
    personal = null,
    invitation = null,
    coverOf,
    onopenstyle,
    oneditstyle,
    onopenpersonal,
    oneditpersonal,
    ontoggleauto,
    ontogglelearning,
    ontrain,
  } = $props();

  let hoveredId = $state(null);

  const leadOf = (pack) => pack.substyles.find((style) => style.is_pack_default) || pack.substyles[0];

  const items = $derived.by(() =>
    packs.map((pack) => {
      const lead = leadOf(pack);
      const summary = lead?.shooting_summary;
      const median = [
        summary?.median_iso ? `ISO ${summary.median_iso}` : null,
        summary?.median_aperture ? `f/${Number(summary.median_aperture).toFixed(1)}` : null,
        summary?.median_focal ? `${Math.round(summary.median_focal)}mm` : null,
      ]
        .filter(Boolean)
        .join(', ');
      return {
        id: lead.id,
        packId: pack.id,
        name: pack.name,
        style: lead,
        cover: coverOf(lead),
        photos: Number(lead?.training_info?.photo_count || 0),
        genre: formatGenreSummary(lead, t, 2),
        inAuto: styleInSmartAuto(lead),
        locked: styleLearningMode(lead) === 'locked',
        learns: styleLearningMode(lead) !== null,
        shifts: Number(learningCounts[pack.id] || 0),
        recent: styleRecentSummary(lead),
        light: normalizedLightBand(lead),
        median,
      };
    }),
  );

  const totalPhotos = $derived(items.reduce((acc, item) => acc + item.photos, 0));
  const activeAuto = $derived(items.filter((item) => item.inAuto).length);
  const recentPhotos = $derived(items.reduce((acc, item) => acc + item.recent.photos, 0));
  const recentSets = $derived(items.reduce((acc, item) => acc + item.recent.sets, 0));
  const collageCovers = $derived(items.map((item) => item.cover).filter(Boolean).slice(0, 4));

  const personalInfo = $derived.by(() => {
    if (!items.length) return null;
    return {
      locked: personal ? styleLearningMode(personal) === 'locked' : false,
      shifts: Number(learningCounts.personal || 0),
      cover: collageCovers[0] || null,
    };
  });

  const invitationInfo = $derived.by(() => {
    if (!invitation || !invitation.count) return null;
    const label = invitation.scene
      ? sceneLabel(invitation.scene, t)
      : invitation.name || t('styles.otherScenes');
    return { label, count: Number(invitation.count || 0) };
  });
</script>

{#if !items.length}
  <section class="ae-hero">
    <div>
      <h2>{t('styles.exploreStandbyTitle')}</h2>
      <p>{t('styles.exploreStandbyBody')}</p>
    </div>
    <div class="ae-kpis">
      <div class="ae-kpi">
        <span>{t('styles.autoShort')}</span>
        <strong>{t('styles.classicAuto')}</strong>
      </div>
      <div class="ae-kpi">
        <span>{t('styles.yourStyles')}</span>
        <strong>0</strong>
      </div>
    </div>
  </section>

  <section class="ae-standby">
    <p class="ae-standby-kicker">{t('styles.smartAlterEgo')}</p>
    <h3>{t('styles.exploreStandbyStep')}</h3>
    <Button variant="primary" size="sm" onclick={ontrain}>{t('styles.emptyTrain')}</Button>
  </section>
{:else}
  <StyleHeroCard
    name={t('styles.smartAlterEgo')}
    meta={t('styles.exploreSubtitle')}
    cover={items.find((item) => item.cover)?.cover ?? null}
    stats={[
      { label: t('styles.inAuto'), value: `${activeAuto} / ${items.length}` },
      { label: t('styles.statsPhotos'), value: totalPhotos.toLocaleString() },
      ...(recentPhotos > 0
        ? [{ label: t('styles.statsRecent'), value: t('styles.statsRecentValue', { photos: recentPhotos, sets: recentSets }) }]
        : []),
    ]}
  />

  <div class="ae-grid">
    <AlterEgoStage
      {items}
      personal={personalInfo}
      invitation={invitationInfo}
      {hoveredId}
      onhover={(id) => (hoveredId = id)}
      onselect={(styleId) => onopenstyle?.(styleId)}
      onpersonal={() => onopenpersonal?.()}
      ontrain={() => ontrain?.()}
    />

    <aside class="ae-roster">
      <div class="ae-roster-head">
        <GroupHead label={t('styles.yourStyles')} count={items.length} />
      </div>

      <div class="ae-roster-grid">
        {#each items as item (item.id)}
          {@const share = totalPhotos ? Math.round((item.photos / totalPhotos) * 100) : 0}
          <article
            class="ae-card"
            class:hovered={hoveredId === item.id}
            class:off={!item.inAuto}
            onpointerenter={() => (hoveredId = item.id)}
            onpointerleave={() => hoveredId === item.id && (hoveredId = null)}
          >
            <button type="button" class="ae-card-open" onclick={() => onopenstyle?.(item.id)}>
              <span class="ae-card-frame">
                {#if item.cover}
                  <img src={item.cover} alt="" loading="lazy" decoding="async" />
                {:else}
                  <CoverPlaceholder name={item.name} dense />
                {/if}
              </span>
              <span class="ae-card-body">
                <strong class="ae-name">{item.name}</strong>
                {#if item.genre}<span class="ae-genre">{item.genre}</span>{/if}
                <span class="ae-meter"><i style:width={`${share}%`}></i></span>
                <span class="ae-meta">
                  <span>{item.photos.toLocaleString()} ({share}%)</span>
                  {#if item.shifts > 0 && !item.locked}
                    <em class="tone-cyan">{t('styles.shiftsCount', { count: item.shifts })}</em>
                  {/if}
                </span>
              </span>
            </button>

            <div class="ae-card-bar">
              <div class="ae-card-toggles">
                {#if item.learns}
                <button
                  type="button"
                  class="ae-pill"
                  class:is-on={item.inAuto}
                  aria-pressed={item.inAuto}
                  onclick={() => ontoggleauto?.(item.packId, !item.inAuto)}
                >
                  <svg class="ae-pill-dial" viewBox="0 0 16 16" aria-hidden="true">
                    <path d="M4.1 11.9a5.5 5.5 0 1 1 7.8 0" />
                    <path d="M8 8 11.1 4.9" />
                    <circle cx="8" cy="8" r="1.2" fill="currentColor" stroke="none" />
                  </svg>
                  <span>{t('styles.autoShort')}</span>
                </button>
                <button
                  type="button"
                  class="ae-pill"
                  class:is-learning={!item.locked}
                  class:is-locked={item.locked}
                  aria-pressed={!item.locked}
                  onclick={() => ontogglelearning?.(item.packId, item.locked ? 'on' : 'locked')}
                >
                  <span class="ae-pill-dot" aria-hidden="true"></span>
                  <span>{item.locked ? t('styles.locked') : t('styles.learnShort')}</span>
                </button>
                {/if}
              </div>
              <Button size="sm" variant="ghost" onclick={() => oneditstyle?.(item.id)}>
                {t('styles.quickEdit')}
              </Button>
            </div>
          </article>
        {/each}
      </div>

      <footer class="ae-roster-foot">
        <div
          class="ae-foot-tile"
          role="group"
          onpointerenter={() => (hoveredId = 'personal')}
          onpointerleave={() => hoveredId === 'personal' && (hoveredId = null)}
        >
          <button type="button" class="ae-foot-open" onclick={() => onopenpersonal?.()}>
            <span class="ae-foot-cover">
              {#if collageCovers.length}
                {#each collageCovers as src (src)}
                  <img {src} alt="" loading="lazy" decoding="async" />
                {/each}
              {:else}
                <CoverPlaceholder name={t('styles.personalBase')} dense />
              {/if}
            </span>
            <span class="ae-foot-copy">
              <strong>{t('styles.personalBase')}</strong>
              <span>{t('styles.personalBaseMeta')}</span>
            </span>
          </button>
          <Button size="sm" variant="ghost" onclick={() => oneditpersonal?.()}>
            {t('styles.quickEdit')}
          </Button>
        </div>

      </footer>
    </aside>
  </div>
{/if}

<style>
  .ae-hero {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-md);
    flex: none;
    padding: var(--space-sm) var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
  }

  .ae-hero h2 {
    margin: 0 0 var(--space-3xs);
    color: var(--text-bright);
    font: 700 var(--fs-lg) / 1.15 var(--mono);
  }

  .ae-hero p {
    margin: 0;
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }

  .ae-kpis {
    display: flex;
    flex: none;
    gap: var(--space-lg);
  }

  .ae-kpi {
    text-align: right;
    font-family: var(--mono);
  }

  .ae-kpi span {
    display: block;
    margin-bottom: var(--space-3xs);
    color: var(--text-muted);
    font-size: var(--fs-3xs);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .ae-kpi strong {
    color: var(--text-bright);
    font-size: var(--fs-md);
    font-variant-numeric: tabular-nums;
  }

  .ae-standby {
    display: grid;
    place-content: center;
    justify-items: center;
    gap: var(--space-sm);
    flex: 1;
    padding: var(--space-xl);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    text-align: center;
  }

  .ae-standby-kicker {
    margin: 0;
    color: var(--text-muted);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .ae-standby h3 {
    margin: 0;
    color: var(--text-bright);
    font: 700 var(--fs-lg) / 1.25 var(--mono);
  }

  .ae-grid {
    display: grid;
    grid-template-columns: minmax(0, 1.2fr) minmax(0, 0.8fr);
    gap: var(--space-sm);
    flex: 1;
    min-height: 0;
  }

  .ae-roster {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg-subtle);
    overflow: hidden;
  }

  .ae-roster-head {
    padding: var(--space-xs) var(--space-sm);
    border-bottom: 1px solid var(--border);
  }

  .ae-roster-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 7), 1fr));
    align-content: start;
    gap: var(--space-xs);
    flex: 1;
    min-height: 0;
    padding: var(--space-xs) var(--space-sm);
    overflow-y: auto;
  }

  .ae-card {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    overflow: hidden;
    transition: border-color var(--dur-fast) var(--ease-hover);
  }

  .ae-card:hover,
  .ae-card.hovered {
    border-color: var(--border-light);
  }

  .ae-card.off {
    opacity: 0.55;
  }

  .ae-card-open {
    display: flex;
    flex-direction: column;
    padding: var(--space-2xs) var(--space-2xs) 0;
    border: 0;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
  }

  .ae-card-frame {
    position: relative;
    display: block;
    width: 100%;
    aspect-ratio: 2.6 / 1;
    overflow: hidden;
    border-radius: var(--radius-sm);
    background: var(--media-bg);
  }

  .ae-card-frame img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .ae-card-body {
    display: grid;
    gap: var(--space-3xs);
    padding: var(--space-xs) var(--space-3xs);
    min-width: 0;
  }

  .ae-name {
    overflow: hidden;
    color: var(--text-bright);
    font: 700 var(--fs-xs) / 1.15 var(--mono);
    letter-spacing: var(--track-tight);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .ae-genre {
    overflow: hidden;
    color: var(--text-muted);
    font: 400 var(--fs-3xs) / 1.1 var(--mono);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }

  .ae-meter {
    display: block;
    height: var(--space-3xs);
    border-radius: var(--radius-pill);
    background: var(--border);
    overflow: hidden;
  }

  .ae-meter i {
    display: block;
    height: 100%;
    background: var(--primary);
  }

  .ae-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    color: var(--text-muted);
    font: 400 var(--fs-3xs) / 1.1 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .ae-meta em {
    font-style: normal;
  }

  .ae-card-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    padding: var(--space-2xs) var(--space-xs);
    border-top: 1px solid var(--border);
  }

  .ae-card-toggles {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
  }

  .ae-pill {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs) var(--space-sm);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-pill);
    background: var(--bg-input);
    color: var(--text-muted);
    font: 700 var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover),
      background var(--dur-base) var(--ease-out);
  }

  .ae-pill:hover {
    border-color: var(--border-light);
    color: var(--text-bright);
  }

  .ae-pill.is-on {
    border-color: var(--primary-border);
    background: linear-gradient(110deg, var(--shadow-ink), var(--primary));
    box-shadow: 0 0 var(--space-xs) color-mix(in srgb, var(--primary) 35%, transparent);
    color: var(--text-bright);
  }

  .ae-pill.is-learning {
    border-color: var(--border-light);
    background: linear-gradient(
      115deg,
      var(--bg-input) 45%,
      color-mix(in srgb, var(--success) 24%, var(--bg-input))
    );
    color: var(--text-bright);
  }

  .ae-pill.is-locked {
    border-color: var(--border-light);
    background: var(--bg-input);
    color: var(--text-muted);
  }

  .ae-pill-dot {
    width: var(--space-2xs);
    height: var(--space-2xs);
    border-radius: 50%;
    background: var(--border-light);
  }

  .ae-pill.is-learning .ae-pill-dot {
    background: var(--success);
  }

  .ae-pill.is-locked .ae-pill-dot {
    background: var(--text-muted);
  }

  .ae-pill-dial {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.45;
    stroke-linecap: round;
  }

  .ae-roster-foot {
    display: grid;
    gap: var(--space-2xs);
    padding: var(--space-xs) var(--space-sm);
    border-top: 1px solid var(--border);
    background: var(--bg-elevated);
  }

  .ae-foot-tile {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    padding: var(--space-2xs) var(--space-xs);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
  }

  .ae-foot-open {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    flex: 1;
    min-width: 0;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
  }

  .ae-foot-cover {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: minmax(0, 1fr);
    flex: none;
    width: calc(var(--space-xl) * 1.7);
    aspect-ratio: 3 / 2;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--media-bg);
  }

  .ae-foot-cover img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .ae-foot-copy {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .ae-foot-copy strong {
    color: var(--text-bright);
    font: 700 var(--fs-2xs) / 1.15 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  .ae-foot-copy span {
    overflow: hidden;
    color: var(--text-muted);
    font: 400 var(--fs-3xs) / 1.2 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tone-cyan {
    color: var(--success);
  }

  @media (max-width: 68rem) {
    .ae-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
