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
  import StepFlow from './StepFlow.svelte';
  import StyleHeroCard from './StyleHeroCard.svelte';
  import {
    coreStore,
    onTrainSnapshot,
    onTrainStream,
    trainingSnapshot,
    pauseTraining,
    cancelTraining,
    computeToneBars,
    t,
  } from '../lib/train-bridge.js';
  import MotionOverlay from '../motion/MotionOverlay.svelte';
  import { presets } from '../motion/presets.js';

  // Running training: pack hero over the transfer scene (photos, profile, time
  // left), the four steps with the current one lit, the forming tone
  // fingerprint and the photos read so far, with the scenes seen among them
  // and what the fit learned. `finished`: the result is in; `onfinish` runs
  // once the last step has been lit its time.
  let { name = '', thumbs = [], finished = false, onfinish = () => {} } = $props();

  // Prefer the live RAW preview stream (rolling, deep pass); fall back to the
  // selected plan samples before the stream produces anything.
  let streamThumbs = $state([]);
  $effect(() => onTrainStream(() => (streamThumbs = ($coreStore.trainingStreamThumbs || []).map((thumb) => thumb.url))));
  const gridThumbs = $derived((streamThumbs.length ? streamThumbs : thumbs).slice(0, 16));

  const FLOW = ['train.flowRead', 'train.flowSee', 'train.flowLearn', 'train.flowPack'];
  const READ_STEPS = new Set(['materialize_corpus', 'aggregate_fast_results']);
  // What a number not known yet shows.
  const NONE = '—';
  // Each of the four steps stays lit at least this long once the screen
  // enters it, the last one before the finished style opens: a fit of seconds
  // after minutes of SEE would flash by. The screen paces; the training never
  // waits.
  const STEP_DWELL_MS = 1500;

  let phase = $state('');
  let step = $state('');
  let photos = $state(NONE);
  let profile = $state(NONE);
  let time = $state(NONE);
  let substyle = $state('');
  let failure = $state('');
  let preview = $state(null);
  let scenes = $state([]);
  let learned = $state('');
  // The lit step trails the backend's by at most one dwell a step; the hero
  // names it with the label the backend last gave it.
  let lit = $state(0);
  let litAt = performance.now();
  let restored = false;
  let labels = $state([]);

  const pad = (value) => String(value).padStart(2, '0');
  const fmt = (seconds) => {
    const whole = Math.max(0, Math.round(seconds));
    return `${pad(Math.floor(whole / 60))}:${pad(whole % 60)}`;
  };

  // The step of the four the backend's step belongs to; before its first
  // step, the phase tells.
  const flow = $derived.by(() => {
    if (step.startsWith('scan_') || step.startsWith('parse_') || READ_STEPS.has(step)) return 0;
    if (step.startsWith('fit_')) return 2;
    if (step === 'commit_family') return 3;
    if (step) return 1;
    return phase === 'fit' ? 2 : phase === 'deep' ? 1 : 0;
  });
  const stepLabel = $derived.by(() => {
    if (!step) return t('train.deepProgress.starting');
    const key = `train.deepProgress.step.${step}`;
    return t(key) === key ? '' : t(key);
  });
  const meta = $derived([labels[lit], substyle].filter(Boolean).join(', '));
  const stats = $derived([
    { label: t('train.progressPhotos'), value: photos },
    { label: t('train.deepProgress.profile'), value: profile },
    { label: '', value: time },
  ]);

  // The fingerprint starts neutral and morphs as each adjustment_preview arrives;
  // a tenth smaller than the preset, as in Styles' Stats.
  const bars = $derived(computeToneBars(preview || {}));
  const radar = $derived({
    ...presets.fingerprint.settings,
    scale: 110,
    values: bars.map((bar) => bar.level / 100),
    labels: bars.map((bar) => bar.code),
  });
  // Each value goes beside the label the effect draws for its axis: clockwise
  // from 12 o'clock, 0.385 of the shorter side out, pushed out by half the
  // label's 5x7 box (glyph cells of 0.455% of that side). Above the label in
  // the upper half, below it in the lower one.
  const marks = $derived(
    preview
      ? bars.map((bar, index) => {
          const angle = (index / bars.length) * 2 * Math.PI;
          const dx = Math.sin(angle);
          const dy = -Math.cos(angle);
          const reach = Math.abs(dx) * ((bar.code.length * 6 - 1) / 2) + Math.abs(dy) * 3.5;
          return { key: bar.key, value: bar.value, dx, dy, reach, up: dy < 0 };
        })
      : [],
  );
  const seen = $derived(
    scenes
      .slice(0, 3)
      .map(([label, count]) => `${t(`train.deepProgress.scene.${label}`)} ${count}`)
      .join(', '),
  );

  // A finished or idle state is the result's, or a previous run's.
  const SHOWN = new Set(['running', 'paused', 'failed', 'cancelled']);

  function applySnapshot(snapshot) {
    if (!SHOWN.has(snapshot?.status)) return;
    phase = snapshot.phase || phase;
    step = snapshot.step || '';
    labels[flow] = stepLabel;
    if (!restored) {
      restored = true;
      lit = flow;
      litAt = performance.now();
    }
    substyle = snapshot.current_substyle || '';
    // The stage's own counter first: the light probes after the last photo.
    photos = snapshot.stage_total
      ? `${snapshot.stage_processed || 0}/${snapshot.stage_total}`
      : snapshot.deep_planned
        ? `${snapshot.deep_processed || 0}/${snapshot.deep_planned}`
        : NONE;
    profile = snapshot.fit_total > 0 ? `${pad(Math.max(1, snapshot.fit_index || 0))}/${pad(snapshot.fit_total)}` : NONE;
    // A zero while the run still works is no estimate: it read as a stopped
    // clock at 00:00 halfway through a training.
    time = Number.isFinite(snapshot.eta_seconds) && snapshot.eta_seconds > 0 ? fmt(snapshot.eta_seconds) : NONE;
    failure = snapshot.error || '';
    // Both are the photos the deep pass has completed: none while the develops
    // are read.
    preview = snapshot.adjustment_preview || null;
    scenes = snapshot.deep_scenes || [];
    learned = [
      snapshot.learned_photos && t('train.deepProgress.learned.photos', { count: snapshot.learned_photos }),
      snapshot.learned_light && t('train.deepProgress.learned.light'),
      snapshot.learned_white && t('train.deepProgress.learned.white'),
      snapshot.learned_black_white && t('train.deepProgress.learned.blackWhite', { count: snapshot.learned_black_white }),
    ]
      .filter(Boolean)
      .join(', ');
  }

  const target = $derived(finished ? FLOW.length : flow);
  $effect(() => {
    if (target <= lit) return;
    const timer = setTimeout(
      () => {
        if (lit === FLOW.length - 1) {
          onfinish();
          return;
        }
        lit += 1;
        litAt = performance.now();
      },
      Math.max(0, litAt + STEP_DWELL_MS - performance.now()),
    );
    return () => clearTimeout(timer);
  });

  $effect(() => {
    trainingSnapshot().then(applySnapshot).catch(() => {});
    return onTrainSnapshot(({ snapshot }) => applySnapshot(snapshot));
  });
</script>

<StyleHeroCard {name} {meta} {stats}>
  {#snippet backdrop()}
    <MotionOverlay effect={presets.xferteleport.effectId} settings={presets.xferteleport.settings} />
  {/snippet}
  {#snippet actions()}
    <Button size="sm" onclick={pauseTraining} data-training-control>{t('train.deepProgress.pause')}</Button>
    <Button size="sm" onclick={cancelTraining} data-training-control>{t('train.deepProgress.cancel')}</Button>
  {/snippet}
</StyleHeroCard>

<StepFlow steps={FLOW.map((key) => t(key))} current={lit} />

{#if failure}
  <section class="train-run-block train-run-failure">
    <h4>{t('train.failureTitle')}</h4>
    <p>{failure}</p>
  </section>
{:else}
  <div class="train-run-stats">
    <figure class="train-run-block train-run-radar" aria-label={t('train.deepProgress.fingerprint')}>
      <MotionOverlay effect={presets.fingerprint.effectId} settings={radar} />
      <div class="train-run-values">
        {#each marks as mark (mark.key)}
          <span class:up={mark.up} style:--dx={mark.dx} style:--dy={mark.dy} style:--reach={mark.reach}>{mark.value}</span>
        {/each}
      </div>
    </figure>
    <div class="train-run-side">
      <section class="train-run-block train-run-photos">
        {#each gridThumbs as src, index (index)}
          <img {src} alt="" />
        {/each}
      </section>
      {#if seen}
        <p class="train-run-line">{seen}</p>
      {/if}
      {#if learned && lit >= 2}
        <p class="train-run-line">{learned}</p>
      {/if}
    </div>
  </div>
{/if}

<style>
  /* Two columns under the hero, as Styles' Stats: the radar, then the photos. */
  .train-run-stats {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    flex: 1;
    gap: var(--space-md);
    min-height: calc(var(--space-xl) * 9);
  }

  .train-run-block {
    margin: 0;
    padding: var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }

  /* The effect centres the radar on the shorter side of whatever box it gets. */
  .train-run-radar {
    position: relative;
  }

  /* The effect's canvas box, measured in its shorter side as the effect is. */
  .train-run-values {
    position: absolute;
    inset: 0;
    container-type: size;
    pointer-events: none;
  }

  .train-run-values span {
    --cell: 0.455cqmin;
    --out: calc(38.5cqmin + var(--reach) * var(--cell));
    position: absolute;
    left: calc(50% + var(--dx) * var(--out));
    top: calc(50% + var(--dy) * var(--out) + 3.5 * var(--cell) + var(--space-3xs));
    translate: -50% 0;
    color: var(--text-bright);
    font: 700 var(--fs-base) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .train-run-values span.up {
    top: calc(50% + var(--dy) * var(--out) - 3.5 * var(--cell) - var(--space-3xs));
    translate: -50% -100%;
  }

  /* The photos take the column; the scene line, once there, sits under them. */
  .train-run-side {
    display: grid;
    grid-template-rows: minmax(0, 1fr);
    gap: var(--space-xs);
    min-height: 0;
  }

  .train-run-line {
    margin: 0;
    color: var(--text);
    font: var(--fs-base) / 1.4 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .train-run-photos {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--space-xl) * 2.5), 1fr));
    align-content: start;
    gap: var(--space-2xs);
    min-height: 0;
    overflow: hidden;
  }

  .train-run-photos img {
    width: 100%;
    aspect-ratio: 1;
    object-fit: cover;
    background: var(--media-bg);
  }

  .train-run-failure {
    display: grid;
    gap: var(--space-xs);
    border-color: var(--error);
  }

  .train-run-failure h4 {
    margin: 0;
    color: var(--error);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .train-run-failure p {
    margin: 0;
    color: var(--text);
    font: var(--fs-2xs) / 1.5 var(--mono);
    user-select: text;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  @media (max-width: 64rem) {
    .train-run-stats {
      grid-template-columns: 1fr;
    }

    .train-run-radar {
      aspect-ratio: 1;
    }
  }
</style>
