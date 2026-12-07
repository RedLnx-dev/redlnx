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
  import { untrack } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import Checkbox from '../atoms/Checkbox.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import AlertMark from '../atoms/AlertMark.svelte';
  import { formatBytes } from '../lib/format-bytes.js';
  import SecurityBlocks from './SecurityBlocks.svelte';
  import {
    CHECK_STAGES,
    PROPRIETARY_ENGINES,
    setOssOnly,
    installCameraLooks,
    installEngine,
    installModels,
    runSystemCheck,
    securityBlocks,
    setFacesConsent,
    systemCheck,
    watchSecurityBlocks,
  } from '../lib/system-check.svelte.js';
  import { linuxVulkanPackageHint } from '../lib/settings-bridge.js';

  // `faces`: the onboarding's answer to saving faces, before it is saved.
  let { tr, autostart = false, onmodels = null, faces = null } = $props();

  const ENGINE_NAMES = {
    cuda: 'CUDA',
    'tensorrt-rtx': 'TensorRT-RTX',
    migraphx: 'MIGraphX',
    vulkan: 'Vulkan',
    directml: 'DirectML',
    metal: 'CoreML',
    cpu: 'CPU',
  };
  const FAMILY_KEYS = {
    subject: 'settings.checkFamilySubject',
    hair: 'settings.featureModelHair',
    subjectEdge: 'settings.featureModelSubjectEdge',
    click: 'settings.featureModelClick',
    sky: 'settings.featureModelSky',
    skyEdge: 'settings.featureModelSkyEdge',
    depth: 'settings.featureModelDepth',
    faces: 'settings.featureModelFaceParts',
    upright: 'settings.checkFamilyUpright',
    denoise: 'settings.checkFamilyDenoise',
  };
  const MODEL_NAMES = {
    'birefnet-general': 'BiRefNet',
    'birefnet-lite': 'BiRefNet Lite',
    'birefnet-lite-512': 'BiRefNet Lite',
    'birefnet-dynamic-512': 'BiRefNet 512',
    rvm: 'RVM',
    'birefnet-matting': 'BiRefNet Matting',
    'vitmatte-small': 'ViTMatte',
    'vitmatte-base': 'ViTMatte-B',
    'birefnet-hr-matting': 'BiRefNet HR Matting',
    'zim-vitb': 'ZIM-B',
    'efficient-sam': 'EfficientSAM',
    'upernet-sky': 'UperNet',
    'depth-anything-v2-small': 'Depth Anything V2',
    'face-parts-resnet18': 'YuNet, ResNet-18',
    'arcface-r50': 'ArcFace R50',
    geocalib: 'GeoCalib',
    treenet: 'TreeNet',
    ansel: 'Ansel',
    rawnind: 'RawNIND',
  };
  const result = $derived(systemCheck.result);
  const jobs = $derived(systemCheck.jobs);
  // MIGraphX is open source on Linux; on Windows it is AMD's closed plugin.
  const isProprietary = (id) => PROPRIETARY_ENGINES.has(id) || (id === 'migraphx' && result?.migraphxCatalog);
  const engineOptions = $derived(
    (result?.engines || []).filter((engine) => !systemCheck.ossOnly || !isProprietary(engine.id)),
  );
  // On AMD under Linux the MIGraphX core carries WebGPU: it is the pick.
  const recommended = $derived(
    systemCheck.ossOnly && PROPRIETARY_ENGINES.has(result?.engine)
      ? 'vulkan'
      : result?.migraphx && !result?.migraphxCatalog
        ? 'migraphx'
        : result?.engine,
  );
  // TensorRT-RTX rides on CUDA, and on Windows MIGraphX on DirectML:
  // offered beside the engine, recommended with it.
  const isRecommended = (id) =>
    id === recommended ||
    (id === 'tensorrt-rtx' && result?.tensorrtRtx && recommended === 'cuda') ||
    (id === 'migraphx' && result?.migraphxCatalog && recommended === 'directml');
  const installBusy = $derived(jobs.engine === 'queued' || jobs.engine === 'running');
  const missing = $derived(new Set(result?.missingModels || []));
  const shareOf = (bytes) => (bytes == null ? '—' : formatBytes((bytes * result.memory.share) / 100));

  $effect(() => {
    const answer = faces;
    untrack(() => setFacesConsent(answer));
  });

  $effect(() => {
    if (autostart && systemCheck.phase === 'idle') void runSystemCheck();
  });

  // Shown in onboarding and Settings; the system status starts the same watch.
  $effect(() => {
    void watchSecurityBlocks();
  });

  // RVM stands in for the Subject on people only, and says so; ArcFace R50
  // carries its non-commercial licence.
  function modelName(id) {
    if (id === 'rvm') return tr('settings.checkPeopleOnly', { model: MODEL_NAMES.rvm });
    if (id === 'arcface-r50') return tr('settings.faceModelR50');
    return MODEL_NAMES[id] || id;
  }

  function leftOut(family) {
    return family.need == null
      ? tr('settings.checkNotOnEngine', { engine: ENGINE_NAMES[result.engine] || result.engine })
      : tr('settings.checkNeedsMemory', { need: formatBytes(family.need), space: formatBytes(result.space) });
  }

  function jobLabel(state, idleKey) {
    if (state === 'queued') return tr('settings.checkQueued');
    if (state === 'running') return tr('settings.checkInstalling');
    return tr(idleKey);
  }

  // The download an engine's Install takes, where the backend knows it.
  function installLabel(engine) {
    return engine.downloadBytes && !installBusy
      ? tr('settings.checkInstallSize', { size: formatBytes(engine.downloadBytes) })
      : jobLabel(jobs.engine, 'settings.checkInstall');
  }
</script>

{#if securityBlocks.list.length}
  <div class="security"><SecurityBlocks {tr} /></div>
{/if}
{#if systemCheck.phase === 'checking'}
  <ol class="stages" aria-live="polite">
    {#each CHECK_STAGES as stage, index (stage)}
      <li class:done={index < systemCheck.stage} class:active={index === systemCheck.stage}>
        <span class="mark">
          {#if index < systemCheck.stage}
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8.5l3 3 6-7" /></svg>
          {:else if index === systemCheck.stage}
            <Spinner size="1rem" label={tr(stage)} />
          {/if}
        </span>
        {tr(stage)}
      </li>
    {/each}
  </ol>
{:else if systemCheck.phase === 'done' && result}
  {#if result.engines.some((engine) => isProprietary(engine.id))}
    <div class="oss">
      <Checkbox
        checked={systemCheck.ossOnly}
        label={tr('settings.checkOssOnly')}
        onchange={(event) => setOssOnly(event.currentTarget.checked)}
      />
      <span>{tr('settings.checkOssOnlyBody')}</span>
    </div>
  {/if}
  <div class="tiles">
    <section class="tile">
      <span class="kicker">{tr('settings.checkGpu')}</span>
      <strong>{result.gpu || tr('settings.checkNoGpu')}</strong>
      {#if engineOptions.length}
        <ul class="engines">
          {#each engineOptions as engine (engine.id)}
            <li>
              <span class="engine-name">{ENGINE_NAMES[engine.id] || engine.id}</span>
              <span class="license" class:closed={isProprietary(engine.id)}>
                {tr(isProprietary(engine.id) ? 'settings.checkProprietary' : 'settings.checkOpenSource')}
              </span>
              {#if isRecommended(engine.id)}<span class="pick">{tr('settings.checkRecommended')}</span>{/if}
              <span class="engine-state">
                {#if engine.active}
                  <span class="ready">{tr('settings.checkInUse')}</span>
                {:else if engine.installed}
                  <span class="ready">{tr('settings.checkInstalled')}</span>
                {:else}
                  <Button variant={isRecommended(engine.id) ? 'primary' : 'secondary'} size="sm" disabled={installBusy} onclick={() => installEngine(engine.id)}>
                    {installLabel(engine)}
                  </Button>
                {/if}
              </span>
              {#if engine.id === 'migraphx' && result.migraphxCatalog && !engine.installed}
                <span class="note">{tr('settings.checkMigraphxCatalogNote')}</span>
              {/if}
              {#if engine.id === 'vulkan' && result.linux && !engine.installed}
                <span class="note">{linuxVulkanPackageHint()}</span>
              {/if}
            </li>
          {/each}
        </ul>
        {#if jobs.engine === 'done'}<span class="note">{tr('settings.checkRestart')}</span>{/if}
      {:else}
        <p>{tr('settings.checkEngine', { engine: ENGINE_NAMES[result.engine] || result.engine })}</p>
        <span class="ready">{tr('settings.checkReady')}</span>
      {/if}
      {#if result.cudaDriver && !systemCheck.ossOnly}
        <span class="note">{tr('settings.checkCudaDriver', { branch: result.cudaDriver })}</span>
      {/if}
    </section>

    <section class="tile">
      <span class="kicker">{tr('settings.checkModels')}</span>
      <strong>{tr(result.tier === 'quality' ? 'settings.checkTierQuality' : 'settings.checkTierLight')}</strong>
      <p>{tr(result.tier === 'quality' ? 'settings.checkTierQualityBody' : 'settings.checkTierLightBody')}</p>
      <ul class="families">
        {#each result.families as family (family.family)}
          <li class:off={!family.models.length}>
            <span class="family-name">{tr(FAMILY_KEYS[family.family])}</span>
            {#if family.models.length}
              <span class="family-models">
                {#each family.models as id, index (id)}
                  {#if index}<span>, </span>{/if}
                  <span class:missing={missing.has(id)}>{modelName(id)}</span>
                {/each}
                {#if family.models.some((id) => missing.has(id))}
                  <span class="missing-mark"><AlertMark size={14} /></span>
                {/if}
              </span>
            {:else}
              <span>{leftOut(family)}</span>
            {/if}
          </li>
        {/each}
      </ul>
      {#if result.licenses.length}
        <span class="license">{tr('settings.checkOpenSource')}, {result.licenses.join(', ')}</span>
      {/if}
      {#if result.missingModels.length}
        <span class="missing">{tr('settings.checkModelsMissing', { count: result.missingModels.length })}</span>
        <div class="actions">
          <Button variant="primary" disabled={jobs.models !== 'idle' && jobs.models !== 'error'} onclick={installModels}>
            {jobLabel(jobs.models, 'settings.checkInstallModels')}
          </Button>
          {#if onmodels}
            <Button variant="ghost" onclick={onmodels}>{tr('settings.navAiModels')}</Button>
          {/if}
        </div>
      {:else}
        <span class="ready">{tr('settings.checkModelsReady', { count: result.modelsTotal })}</span>
      {/if}
    </section>

    <section class="tile">
      <span class="kicker">{tr('settings.checkCamera')}</span>
      <strong>{tr('settings.checkCameraTitle')}</strong>
      <p>{tr('settings.cameraLooksDesc')}</p>
      {#if result.cameraLooks}
        <span class="ready">{tr('settings.cameraLooksInstalledCount', { count: result.cameraLooks })}</span>
      {:else}
        <Button variant="secondary" disabled={jobs.camera !== 'idle' && jobs.camera !== 'error'} onclick={installCameraLooks}>
          {jobLabel(jobs.camera, 'settings.checkInstallCamera')}
        </Button>
      {/if}
    </section>

    <section class="tile">
      <span class="kicker">{tr('settings.checkMemory')}</span>
      <strong>{tr('settings.checkMemoryTitle', { share: result.memory.share })}</strong>
      <p>
        {result.memory.gpuBytes == null
          ? tr('settings.memoryShareRam', { ram: shareOf(result.memory.ramBytes) })
          : tr('settings.memoryShareTruth', { ram: shareOf(result.memory.ramBytes), gpu: shareOf(result.memory.gpuBytes) })}
      </p>
    </section>
  </div>
  <p class="foot">{tr('settings.checkBackground')}</p>
{:else}
  <Button variant="secondary" onclick={runSystemCheck}>{tr('settings.checkRun')}</Button>
{/if}

<style>
  .security {
    margin-bottom: var(--space-md);
  }
  .stages {
    display: grid;
    gap: var(--space-sm);
    margin: 0;
    padding: var(--space-lg) 0;
    list-style: none;
  }
  .stages li {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    color: var(--text-muted);
    font: var(--fs-md) / 1.4 var(--sans);
  }
  .stages li.active {
    color: var(--text-bright);
  }
  .stages li.done {
    color: var(--text);
  }
  .mark {
    display: inline-grid;
    place-items: center;
    width: 1.4rem;
    height: 1.4rem;
    color: var(--success);
  }
  .mark svg {
    width: 1rem;
    height: 1rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
  }
  .oss {
    display: grid;
    gap: var(--space-3xs);
    margin-bottom: var(--space-md);
  }
  .oss > span {
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--mono);
  }
  .engines {
    display: grid;
    gap: var(--space-xs);
    width: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .engines li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-xs);
    padding-top: var(--space-xs);
    border-top: 1px solid var(--border);
  }
  .families {
    display: grid;
    gap: var(--space-3xs);
    width: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .families li {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: var(--space-xs);
    color: var(--text);
    font: var(--fs-sm) / 1.4 var(--sans);
  }
  .family-name {
    color: var(--text-bright);
  }
  .families li.off > span {
    color: var(--text-muted);
  }
  .family-models {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
  }
  .missing {
    color: var(--warning);
  }
  .missing-mark {
    margin-left: var(--space-2xs);
    color: var(--warning);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-xs);
  }
  .engine-name {
    color: var(--text-bright);
    font: 600 var(--fs-sm) / 1.3 var(--sans);
  }
  .engine-state {
    margin-left: auto;
  }
  /* One accent: the recommended engine. Licences and states are plain text. */
  .license {
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.4 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .pick {
    padding: var(--space-3xs) var(--space-2xs);
    border-radius: var(--radius-sm);
    background: var(--primary-bg);
    color: var(--primary);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-md);
  }
  .tile {
    display: grid;
    align-content: start;
    justify-items: start;
    gap: var(--space-sm);
    padding: var(--space-lg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }
  .kicker {
    color: var(--primary);
    font: 700 var(--fs-xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  strong {
    color: var(--text-bright);
    font: 600 var(--fs-lg) / 1.3 var(--sans);
  }
  p {
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-sm) / 1.5 var(--sans);
  }
  .ready {
    display: inline-flex;
    align-items: center;
    gap: var(--space-xs);
    color: var(--text-muted);
    font: var(--fs-xs) / 1.4 var(--mono);
  }
  /* A tick drawn from two borders: the lint keeps glyph icons out of the UI. */
  .ready::before {
    content: "";
    width: 0.3em;
    height: 0.6em;
    border: solid var(--text);
    border-width: 0 1.5px 1.5px 0;
    transform: translateY(-0.15em) rotate(45deg);
  }
  .note,
  .foot {
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--mono);
  }
  .foot {
    margin-top: var(--space-md);
  }
  @media (max-width: 54rem) {
    .tiles {
      grid-template-columns: 1fr;
    }
  }
</style>
