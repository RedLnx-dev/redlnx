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
  import Slider from './Slider.svelte';
  import AdvancedDisclosure from './AdvancedDisclosure.svelte';
  import Dropdown from './Dropdown.svelte';
  import Subsection from './Subsection.svelte';
  import Toggle from './Toggle.svelte';
  import Spinner from './atoms/Spinner.svelte';
  import { coreStore, manualEditStore } from './lib/store-bridge.js';
  import { t } from './lib/i18n.js';

  const SECTIONS = [
    {
      sectionKey: 'manualEdit.detail.aiDenoiseSection',
      featured: true,
      rawOnly: true,
      mosaicOnly: true,
      main: {
        field: 'ai_denoise_strength',
        labelKey: 'manualEdit.detail.aiDenoiseStrength',
        min: 0,
        max: 100,
        step: 1,
        defaultValue: 0,
        read: (state) => state.adjustments?.ai_denoise?.enabled ? state.adjustments.ai_denoise.strength : 0,
        commit: (value, store) => {
          store.setAiDenoiseStrength(value, $coreStore.settings.aiDenoiseModel);
        },
      },
      advanced: [],
    },
    {
      sectionKey: 'manualEdit.detail.nrSection',
      autoIso: true,
      lead: [{ path: 'noise_reduction.luminance', labelKey: 'manualEdit.detail.classicDenoise', min: 0, max: 100, step: 1, defaultValue: 0 }],
      main: { path: 'color_noise_reduction.amount', labelKey: 'manualEdit.detail.classicColorDenoise', min: 0, max: 100, step: 1, defaultValue: 25 },
      advanced: [
        {
          // Shows the luminance Detail and writes both Detail fields, so the
          // sidecar keeps both XMP Detail values.
          path: 'noise_reduction.luminance_detail',
          labelKey: 'manualEdit.detail.lumaNrDetail',
          min: 0,
          max: 100,
          step: 1,
          defaultValue: 50,
          commit: (value, store) => {
            store.setAdjustmentsPaths(
              [
                ['noise_reduction.luminance_detail', value],
                ['color_noise_reduction.detail', value],
              ],
              'noise_reduction.luminance_detail',
            );
          },
        },
      ],
    },
    {
      sectionKey: 'manualEdit.detail.sharpeningSection',
      main: { path: 'sharpening.amount', labelKey: 'manualEdit.detail.sharpenAmount', min: 0, max: 150, step: 1, defaultValue: 60 },
      advanced: [
        { path: 'sharpening.radius', labelKey: 'manualEdit.detail.sharpenRadius', min: 0.5, max: 3.0, step: 0.1, defaultValue: 0.5, float: true },
        { path: 'sharpening.detail', labelKey: 'manualEdit.detail.sharpenDetail', min: 0, max: 100, step: 1, defaultValue: 25 },
        { path: 'sharpening.masking', labelKey: 'manualEdit.detail.sharpenMasking', min: 0, max: 100, step: 1, defaultValue: 0 },
      ],
    },
    {
      sectionKey: 'manualEdit.detail.captureSharpenSection',
      extra: true,
      rawOnly: true,
      main: { path: 'capture_sharpen.amount', labelKey: 'manualEdit.detail.captureSharpenAmount', min: 0, max: 100, step: 1, defaultValue: 0 },
      advanced: [
        { path: 'capture_sharpen.sigma', labelKey: 'manualEdit.detail.captureSharpenSigma', min: 0.5, max: 2.4, step: 0.1, defaultValue: 0.7, float: true },
        { path: 'capture_sharpen.iterations', labelKey: 'manualEdit.detail.captureSharpenIterations', min: 0, max: 20, step: 1, defaultValue: 10 },
      ],
    },
    {
      sectionKey: 'manualEdit.detail.outputSharpenSection',
      extra: true,
      main: {
        path: 'output_sharpening.amount',
        labelKey: 'manualEdit.detail.outputSharpenAmount',
        kind: 'dropdown',
        defaultValue: 'Off',
        options: [
          { value: 'Off', labelKey: 'manualEdit.detail.outputSharpenOff' },
          { value: 'Low', labelKey: 'manualEdit.detail.outputSharpenLow' },
          { value: 'Standard', labelKey: 'manualEdit.detail.outputSharpenStandard' },
          { value: 'Medium', labelKey: 'manualEdit.detail.outputSharpenMedium' },
          { value: 'High', labelKey: 'manualEdit.detail.outputSharpenHigh' },
          { value: 'Maximum', labelKey: 'manualEdit.detail.outputSharpenMaximum' },
        ],
      },
      advanced: [
        {
          path: 'output_sharpening.target',
          labelKey: 'manualEdit.detail.outputSharpenTarget',
          kind: 'dropdown',
          defaultValue: 'Screen',
          options: [
            { value: 'Screen', labelKey: 'manualEdit.detail.outputSharpenScreen' },
            { value: 'Matte', labelKey: 'manualEdit.detail.outputSharpenMatte' },
            { value: 'Glossy', labelKey: 'manualEdit.detail.outputSharpenGlossy' },
            { value: 'HighGloss', labelKey: 'manualEdit.detail.outputSharpenHighGloss' },
            { value: 'Canvas', labelKey: 'manualEdit.detail.outputSharpenCanvas' },
            { value: 'Newsprint', labelKey: 'manualEdit.detail.outputSharpenNewsprint' },
          ],
        },
        { path: 'output_sharpening.detail_boost', labelKey: 'manualEdit.detail.outputSharpenDetailBoost', min: 0, max: 100, step: 1, defaultValue: 0, float: true },
        { path: 'output_sharpening.edge_masking', labelKey: 'manualEdit.detail.outputSharpenEdgeMasking', min: 0, max: 100, step: 1, defaultValue: 0, float: true },
      ],
    },
  ];

  const AUTO_ISO = { path: 'noise_reduction.auto_iso', labelKey: 'manualEdit.detail.nrAutoIso' };

  const aiDenoiseOn = $derived(!!$manualEditStore?.adjustments?.ai_denoise?.enabled);
  const denoising = $derived(aiDenoiseOn && !!$manualEditStore?.denoisePending);
  const autoIsoOn = $derived(!!$manualEditStore?.adjustments?.noise_reduction?.auto_iso);
  const seed = $derived($manualEditStore?.nrAutoSeed ?? null);
  // Only the sliders left at 0 take their seed, so the readout names the ones
  // the render is actually driving from the ISO.
  const seededAmounts = $derived.by(() => {
    if (!autoIsoOn || !seed) return [];
    const adj = $manualEditStore?.adjustments;
    const out = [];
    if (!adj?.noise_reduction?.luminance) out.push(`${t('manualEdit.detail.classicDenoise')} ${seed.luminance}`);
    if (!adj?.color_noise_reduction?.amount) out.push(`${t('manualEdit.detail.classicColorDenoise')} ${seed.color}`);
    return out;
  });
</script>

{#snippet control(spec)}
  {#if spec.kind === 'dropdown'}
    <Dropdown {spec} />
  {:else}
    <Slider {spec} variant="develop" />
  {/if}
{/snippet}

{#snippet spark()}
  <svg class="me-featured-spark" viewBox="0 0 16 16" aria-hidden="true">
    <path d="M10.4 0.8 2.4 8.9h4.8L5.1 15.2l8.5-8.5H8.7Z" />
  </svg>
{/snippet}

{#snippet block(section)}
    <Subsection labelKey={section.sectionKey} leading={section.featured ? spark : undefined} />
    {#if section.rawOnly && $manualEditStore?.renderedSource}
      <div class="me-nr-seed">{t('manualEdit.rawOnly')}</div>
    {:else if section.mosaicOnly && $manualEditStore?.sensorMosaic === false}
      <div class="me-nr-seed">{t('manualEdit.detail.aiDenoiseNeedsMosaic')}</div>
    {:else}
    {#if section.autoIso && !$manualEditStore?.renderedSource}
      <Toggle spec={AUTO_ISO} />
      {#if autoIsoOn}
        <div class="me-nr-seed">
          {seed
            ? seededAmounts.length
              ? `${t('manualEdit.detail.nrAutoIsoApplied')} ISO ${seed.iso}: ${seededAmounts.join(', ')}`
              : t('manualEdit.detail.nrAutoIsoOverridden')
            : t('manualEdit.detail.nrAutoIsoNoIso')}
        </div>
      {/if}
    {/if}
    {#each section.lead ?? [] as spec (spec.path)}
      {@render control(spec)}
    {/each}
    {#if section.advanced.length}
      <AdvancedDisclosure storageKey={`detail.${section.sectionKey}`}>
        {#snippet trigger()}
          {@render control(section.main)}
        {/snippet}
        {#each section.advanced as spec (spec.path)}
          {@render control(spec)}
        {/each}
      </AdvancedDisclosure>
    {:else}
      {@render control(section.main)}
    {/if}
    {/if}
{/snippet}

<div class="me-detail" aria-busy={denoising}>
  {#each SECTIONS.filter((section) => !section.extra) as section (section.sectionKey)}
    {#if section.featured}
      <div class="me-featured" class:is-on={aiDenoiseOn}>
        {@render block(section)}
      </div>
    {:else}
      {@render block(section)}
    {/if}
  {/each}
  <div class="me-detail-extra">
    <AdvancedDisclosure storageKey="detail.extra">
      {#snippet trigger()}
        <Subsection labelKey="manualEdit.detail.extraSection" />
      {/snippet}
      {#each SECTIONS.filter((section) => section.extra) as section (section.sectionKey)}
        {@render block(section)}
      {/each}
    </AdvancedDisclosure>
  </div>
  {#if denoising}
    <div class="me-detail-busy">
      <Spinner size="var(--space-xl)" label={t('manualEdit.zoom.denoising')} />
    </div>
  {/if}
</div>

<style>
  .me-detail {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    padding: var(--space-2xs) var(--space-sm) var(--space-xs);
  }

  /* A card of the Console home: black, softly rounded. Once the
     feature is on, its far end burns to the accent like the Smart thumb of the
     top bar. It grows into the panel padding so its slider stays on the column
     of the others. */
  .me-featured {
    --featured-ink: var(--text-muted);
    --featured-burn: 0%;
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-2xs);
    margin: 0 calc(var(--space-xs) * -1) var(--space-2xs);
    padding: var(--space-xs) calc(var(--space-xs) - 1px);
    background: linear-gradient(
      110deg,
      var(--bg-input) 45%,
      color-mix(in srgb, var(--primary) var(--featured-burn), var(--bg-input))
    );
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    corner-shape: squircle;
    overflow: hidden;
    isolation: isolate;
    transition: border-color var(--dur-base) var(--ease-out);
  }
  .me-detail-busy {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--bg) 60%, transparent);
    pointer-events: none;
  }
  .me-featured.is-on {
    --featured-ink: var(--primary);
    --featured-burn: 22%;
    border-color: var(--primary-border);
  }
  .me-featured :global(.me-subsection) {
    margin-top: 0;
    color: var(--text-bright);
    letter-spacing: var(--track-caps);
  }
  .me-featured.is-on :global(.me-subsection) {
    color: var(--primary);
  }
  .me-featured-spark {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: var(--featured-ink);
    transition:
      fill var(--dur-fast) var(--ease-hover),
      transform var(--dur-base) var(--ease-out);
  }
  .me-featured.is-on .me-featured-spark {
    transform: scale(1.12);
  }

  .me-detail-extra {
    margin-top: var(--space-xs);
  }

  .me-nr-seed {
    font-size: var(--fs-xs);
    color: var(--text-muted);
    padding: 0 0 var(--space-2xs);
  }
</style>
