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
  import { t } from '../lib/train-bridge.js';

  let { result = null, onagain = () => {}, onopen = () => {} } = $props();

  const declared = $derived(
    [result?.declared_context?.genre, result?.declared_context?.note].filter(Boolean).join(' — '),
  );
  const num = (value, digits = 2) => Number(value || 0).toFixed(digits);
  const kept = $derived((result?.phases || []).filter((phase) => phase.kept));
  const abstained = $derived((result?.phases || []).filter((phase) => !phase.kept));
</script>

<div class="recap">
  <article class="surface-panel hero">
    <div>
      <div class="hero-name">{result?.style_name || ''}</div>
      <div class="hero-meta">{result?.source}, {String(result?.grade || '').toUpperCase()}</div>
    </div>
  </article>

  <section class="surface-panel">
    <p class="panel-title">{t('train.jpgRecapTitle')}</p>
    <p class="line">
      {t('train.jpgRecapFiles', { look: result?.look_images ?? 0, files: result?.files_seen ?? 0 })}
    </p>
    {#if declared}
      <p class="line muted">{t('train.jpgRecapDeclared', { context: declared })}</p>
    {/if}
    <p class="line muted">
      {t('train.jpgCountsSoftware', {
        edited: result?.software_edited ?? 0,
        sooc: result?.software_sooc ?? 0,
        unknown: result?.software_unknown ?? 0,
      })}
    </p>
  </section>

  <section class="surface-panel">
    <p class="panel-title">{t('train.jpgRecapScenes')}</p>
    <div class="rows">
      {#each result?.scenes || [] as scene (scene.key)}
        <div class="row">
          <b>{scene.key}</b>
          <span class="tag">{scene.fitted ? t('train.jpgRecapFitted') : t('train.jpgRecapBaked')}</span>
          <small>
            {t('train.jpgRecapSceneLine', {
              photos: scene.photos,
              weight: num(scene.weight),
              consistency: num(scene.consistency),
            })}
          </small>
        </div>
      {/each}
      {#each result?.dropped_clusters || [] as key (key)}
        <p class="line muted">{t('train.jpgRecapDropped', { key })}</p>
      {/each}
    </div>
  </section>

  {#if result?.phase_genre}
    <section class="surface-panel">
      <p class="panel-title">{t('train.jpgRecapPhases')}</p>
      <p class="line">{t('train.jpgRecapPhasesRead', { genre: result.phase_genre })}</p>
      {#if result?.phase_vocabulary_status === 'draft'}
        <p class="line muted">{t('train.jpgRecapPhaseDraft')}</p>
      {/if}
      <div class="rows">
        {#each kept as phase (phase.label)}
          <div class="row">
            <b>{phase.label}</b>
            <small>
              {t('train.jpgRecapPhaseLine', {
                photos: phase.photos,
                cohesion: num(phase.cohesion),
              })}
            </small>
          </div>
        {/each}
        {#each abstained as phase (phase.label)}
          <p class="line muted">
            {t('train.jpgRecapPhaseAbstained', { label: phase.label, photos: phase.photos })}
          </p>
        {/each}
      </div>
    </section>
  {/if}

  <section class="surface-panel">
    <p class="panel-title">{t('train.jpgRecapSkipped')}</p>
    {#if (result?.skipped || []).length}
      {#each result.skipped as skip (skip.reason)}
        <p class="line">{t('train.jpgRecapSkippedLine', { count: skip.count, reason: skip.reason })}</p>
      {/each}
    {:else}
      <p class="line muted">{t('train.jpgRecapNothing')}</p>
    {/if}
  </section>

  <section class="surface-panel">
    <p class="panel-title">{t('train.jpgLookOnlyTitle')}</p>
    <p class="line">{t('train.jpgLookOnlyBody')}</p>
    <p class="line muted">{t('train.fidelityNotLearned')}</p>
  </section>

  <div class="actions">
    <button type="button" class="btn-ghost" onclick={onagain}>{t('train.jpgTrainAnother')}</button>
    <button type="button" class="btn-primary" onclick={onopen}>{t('train.jpgOpenInStyles')}</button>
  </div>
</div>

<style>
  .recap {
    display: grid;
    gap: var(--space-md);
  }
  .surface-panel {
    padding: var(--space-md);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .hero-name {
    color: var(--text-bright);
    font: 300 var(--fs-xl) / 1.1 var(--sans);
  }
  .hero-meta {
    color: var(--text-muted);
    font-family: var(--mono);
    font-size: var(--fs-2xs);
    text-transform: uppercase;
  }
  .panel-title {
    margin: 0 0 var(--space-sm);
    color: var(--primary);
    font-size: var(--fs-sm);
    font-weight: 700;
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .line {
    margin: 0 0 var(--space-2xs);
    color: var(--text);
    font-size: var(--fs-xs);
    line-height: 1.55;
  }
  .muted {
    color: var(--text-muted);
  }
  .rows {
    display: grid;
    gap: var(--space-2xs);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-2xs);
    padding: var(--space-3xs) var(--space-2xs);
    background: var(--bg-subtle);
    border: 1px solid var(--border);
  }
  .row b {
    color: var(--text-bright);
    font-size: var(--fs-xs);
  }
  .row small {
    color: var(--text-muted);
    font-family: var(--mono);
    font-size: var(--fs-2xs);
  }
  .tag {
    color: var(--primary);
    font-size: var(--fs-2xs);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-xs);
  }
</style>
