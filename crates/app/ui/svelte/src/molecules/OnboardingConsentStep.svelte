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
  import ModelTaskIcon from '../atoms/ModelTaskIcon.svelte';
  import MotionOverlay from '../motion/MotionOverlay.svelte';
  import { presets } from '../motion/presets.js';

  // Final step: reward the taste quiz with the live WebGL tone-fingerprint
  // radar from Styles beside the closing message and the three local-analysis
  // preferences.
  let { tr, consents, editingPreferences = {}, answeredCount = 0, onchange } = $props();

  const RADAR_AXES = [
    { key: 'contrast', label: 'CONT' },
    { key: 'highlightRecovery', label: 'HIGH' },
    { key: 'shadowLift', label: 'SHAD' },
    { key: 'mood', label: 'MOOD' },
    { key: 'whiteBalanceBias', label: 'WARM' },
    { key: 'skinToneWarmth', label: 'SKIN' },
    { key: 'saturationTaste', label: 'SATU' },
    { key: 'clarity', label: 'CLAR' },
    { key: 'intensity', label: 'PUSH' },
  ];

  const OPTIONS = [
    { key: 'embedding', icon: 'search', title: 'wizard.consentEmbedding', body: 'wizard.consentEmbeddingBody' },
    { key: 'semantic', icon: 'scene', title: 'wizard.consentSemantic', body: 'wizard.consentSemanticBody' },
    { key: 'faces', icon: 'people', title: 'wizard.consentFaces', body: 'wizard.consentFacesBody' },
  ];

  function likertToRadar(value) {
    const clamped = Math.max(1, Math.min(5, Number(value) || 3));
    return 0.14 + ((clamped - 1) / 4) * 0.72;
  }

  const radar = $derived({
    ...presets.fingerprint.settings,
    scale: 104,
    values: RADAR_AXES.map((axis) => likertToRadar(editingPreferences?.[axis.key])),
    labels: RADAR_AXES.map((axis) => axis.label),
  });
</script>

<section class="ready-step">
  <header class="hero">
    <h3 class="headline">{tr('wizard.readyHeadline')}</h3>
  </header>

  <div class="grid">
    <figure class="card radar-card" aria-label={tr('wizard.readyRadarKicker')}>
      <div class="card-head">
        <span class="kicker">{tr('wizard.readyRadarKicker')}</span>
        <span class="tag">
          {answeredCount > 0
            ? tr('wizard.readyRadarPairs', { count: answeredCount })
            : tr('wizard.readyRadarBaseline')}
        </span>
      </div>
      <div class="radar-stage">
        <MotionOverlay effect={presets.fingerprint.effectId} settings={radar} />
      </div>
      <figcaption class="radar-foot">{tr('wizard.readyRadarFoot')}</figcaption>
    </figure>

    <div class="card closing-card">
      <div class="story">
        <p class="message">{tr('wizard.readyMessage')}</p>
        <p class="thanks">{tr('wizard.readyThanks')}</p>
      </div>

      <div class="prefs">
        <div class="card-head">
          <span class="kicker">{tr('wizard.readyPrefsKicker')}</span>
          <span class="tag">{tr('wizard.readyPrefsLocal')}</span>
        </div>

        <div class="options">
          {#each OPTIONS as option (option.key)}
            <button
              type="button"
              class="option"
              class:on={consents[option.key]}
              role="checkbox"
              aria-checked={consents[option.key]}
              onclick={() => onchange?.(option.key, !consents[option.key])}
            >
              <span class="glyph" aria-hidden="true">
                <ModelTaskIcon task={option.icon} size={17} />
              </span>
              <span class="what">
                <strong>{tr(option.title)}</strong>
                <span>{tr(option.body)}</span>
              </span>
              <span class="check" class:checked={consents[option.key]} aria-hidden="true">
                {#if consents[option.key]}<ModelTaskIcon task="done" size={13} />{/if}
              </span>
            </button>
          {/each}
        </div>
      </div>
    </div>
  </div>
</section>

<style>
  .ready-step {
    box-sizing: border-box;
    display: grid;
    align-content: start;
    gap: var(--space-lg);
    width: min(100%, 64rem);
    margin: 0 auto;
    padding: var(--space-md) var(--space-md) var(--space-lg);
  }

  .hero {
    display: grid;
    gap: var(--space-xs);
  }

  .headline {
    margin: 0;
    color: var(--primary);
    font: 800 min(calc(var(--fs-xl) * 2.5 - 2px), 5.6vh) / 1 var(--sans);
    letter-spacing: var(--track-dense);
    text-transform: uppercase;
  }

  .grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.15fr);
    gap: var(--space-lg);
    align-items: stretch;
  }

  .card {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: var(--space-md);
    margin: 0;
    padding: var(--space-lg);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--panel-glow), var(--bg-subtle);
  }

  .card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
  }

  .kicker {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .tag {
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.2 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  .radar-stage {
    position: relative;
    flex: 1;
    min-height: 20rem;
  }

  .radar-foot {
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--sans);
  }

  .closing-card {
    justify-content: space-between;
    gap: var(--space-lg);
  }

  .story {
    display: grid;
    gap: var(--space-sm);
  }

  .message {
    margin: 0;
    color: var(--text-bright);
    font: var(--fs-md) / 1.6 var(--sans);
  }

  .thanks {
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-sm) / 1.55 var(--sans);
  }

  .prefs {
    display: grid;
    gap: var(--space-sm);
    padding-top: var(--space-md);
    border-top: 1px solid var(--border);
  }

  .options {
    display: grid;
    gap: var(--space-xs);
  }

  .option {
    display: flex;
    align-items: flex-start;
    gap: var(--space-sm);
    min-width: 0;
    padding: var(--space-sm) var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    color: var(--text);
    font-family: var(--sans);
    font-weight: 400;
    text-align: left;
    text-transform: none;
    letter-spacing: normal;
    cursor: pointer;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .option:hover {
    border-color: var(--text-muted);
  }

  .option.on {
    border-color: var(--border-light);
    background: var(--surface-hover);
  }

  .option.on:hover {
    border-color: var(--text-muted);
  }

  .option:focus-visible {
    outline: none;
    border-color: var(--text-bright);
    box-shadow: var(--focus-ring);
  }

  .glyph {
    display: inline-grid;
    place-items: center;
    flex: none;
    margin-top: var(--space-3xs);
    color: var(--text-muted);
    transition: color var(--dur-fast) var(--ease-hover);
  }

  .option.on .glyph {
    color: var(--text-bright);
  }

  .what {
    display: grid;
    flex: 1;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .what strong {
    color: var(--text-bright);
    font: 600 var(--fs-sm) / 1.3 var(--sans);
  }

  .what > span {
    color: var(--text-muted);
    font: var(--fs-xs) / 1.45 var(--sans);
  }

  .check {
    display: inline-grid;
    place-items: center;
    flex: none;
    width: 1.15rem;
    height: 1.15rem;
    margin-top: var(--space-3xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-bright);
    opacity: 0.65;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover),
      opacity var(--dur-fast) var(--ease-hover);
  }

  .check.checked {
    border-color: var(--text-muted);
    background: var(--surface-glint-strong);
    color: var(--text-bright);
    opacity: 1;
  }

  @media (prefers-reduced-motion: reduce) {
    .option,
    .glyph,
    .check {
      transition: none;
    }
  }

  @media (max-width: 60rem) {
    .grid {
      grid-template-columns: 1fr;
    }

    .radar-stage {
      min-height: 18rem;
    }
  }
</style>
