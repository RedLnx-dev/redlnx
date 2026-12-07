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
  import { onMount, untrack } from 'svelte';
  import Button from '../atoms/Button.svelte';
  import ModelTaskIcon from '../atoms/ModelTaskIcon.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import Tooltip from '../atoms/Tooltip.svelte';
  import { formatBytes } from '../lib/format-bytes.js';
  import { invoke, linuxVulkanPackageHint } from '../lib/settings-bridge.js';
  import { setUpdateChecks, updateCheck } from '../lib/update-check.svelte.js';
  import SecurityBlocks from './SecurityBlocks.svelte';
  import {
    CHECK_STAGES,
    SMART_SEARCH_BYTES,
    installEngine,
    installModels,
    installSearchModel,
    modelDownloadBytes,
    prepareGpuAfterRestart,
    runSystemCheck,
    securityBlocks,
    setFacesConsent,
    systemCheck,
    watchSecurityBlocks,
  } from '../lib/system-check.svelte.js';

  // Before the catalog step: what this computer needs, installed here once.
  // The catalog step restarts the app, which loads the engine installed here.
  let {
    tr,
    consents,
    onconsent,
    resolved = $bindable(false),
    installing = $bindable(false),
    reading = $bindable(true),
    summary = $bindable(''),
  } = $props();

  const ENGINE_NAMES = {
    cuda: 'CUDA',
    'tensorrt-rtx': 'TensorRT-RTX',
    migraphx: 'MIGraphX',
    vulkan: 'WebGPU',
    directml: 'DirectML',
    metal: 'CoreML',
  };
  // Hold the centered hardware reading state long enough for the takeover
  // transition and the staged readout to settle, then cross-fade to setup.
  const MIN_READ_MS = 6500;
  const STAGE_STEP_MS = 1450;
  const FADE_OUT_MS = 160;
  const STAGE_PROGRESS = [14, 38, 64, 88, 100];
  const MIB = 1048576;

  // What the setup installs and prepares by default. Depth, upright and scene
  // recognition start ticked with the essentials and remain un-tickable; face
  // parts starts unticked. Smart Search lives once in Enhance your experience.
  const ESSENTIAL = new Set(['denoise', 'subject', 'sky', 'click', 'depth', 'upright', 'scene']);
  const FEATURES = {
    denoise: { label: 'settings.checkFamilyDenoise', icon: 'denoise' },
    subject: { label: 'settings.checkFamilySubject', icon: 'subject' },
    sky: { label: 'settings.featureModelSky', icon: 'sky' },
    click: { label: 'settings.featureModelClick', icon: 'click' },
    depth: { label: 'settings.featureModelDepth', icon: 'depth' },
    upright: { label: 'settings.checkFamilyUpright', icon: 'upright' },
    scene: { label: 'wizard.setupScene', icon: 'scene' },
    faces: { label: 'settings.featureModelFaceParts', icon: 'face' },
  };
  const ORDER = Object.keys(FEATURES);
  // The offer's families, by the Smart feature tile that owns their models.
  const OFFER_FEATURES = {
    subject: 'subject',
    hair: 'subject',
    subjectEdge: 'subject',
    sky: 'sky',
    skyEdge: 'sky',
    click: 'click',
    depth: 'depth',
    faces: 'faces',
    upright: 'upright',
    denoise: 'denoise',
  };
  // ArcFace R50 is owned by the "Save faces for the Smart Search" toggle, not
  // by the Face parts retouching tile.
  const SEARCH_FACES_MODEL = 'arcface-r50';
  // Readable labels for `runtime-install-progress` artifact ids during model download.
  const ARTIFACT_LABELS = {
    geocalib: 'settings.checkFamilyUpright',
    'depth-anything-v2-small': 'settings.featureModelDepth',
    'zim-vitb': 'settings.featureModelClick',
    'efficient-sam': 'settings.featureModelClick',
    'birefnet-general': 'settings.checkFamilySubject',
    'birefnet-matting': 'settings.featureModelHair',
    'birefnet-hr-matting': 'settings.featureModelSubjectEdge',
    'birefnet-lite-512': 'settings.checkFamilySubject',
    'birefnet-lite': 'settings.checkFamilySubject',
    'birefnet-dynamic-512': 'settings.checkFamilySubject',
    rvm: 'settings.checkFamilySubject',
    modnet: 'settings.checkFamilySubject',
    'upernet-sky': 'settings.featureModelSky',
    'vitmatte-base': 'settings.featureModelSkyEdge',
    'vitmatte-small': 'settings.featureModelSkyEdge',
    'face-parts-resnet18': 'settings.featureModelFaceParts',
    'arcface-r50': 'wizard.setupFaces',
  };

  const alreadyDownloading = systemCheck.phase === 'done' && systemCheck.queue.length > 0;
  let plan = $state([]);
  let chosen = $state(new Set(ESSENTIAL));
  let askWithout = $state(false);
  let declined = $state(false);

  let viewPhase = $state(alreadyDownloading ? 'revealed' : 'reading');
  let minElapsed = $state(alreadyDownloading);
  let visualStage = $state(alreadyDownloading ? CHECK_STAGES.length : 0);
  let fadeTimer = null;

  const revealed = $derived(viewPhase === 'revealed');
  const result = $derived(systemCheck.result);
  const queue = $derived(systemCheck.queue);
  const engineEntry = (id) => result?.engines.find((entry) => entry.id === id) ?? null;

  // On AMD under Linux the MIGraphX core carries WebGPU, so it is the primary
  // engine to install (matching SystemCheck.svelte).
  const offerEngineId = $derived(result?.engine ?? '');
  const primaryEngineId = $derived(
    result?.migraphx && !result?.migraphxCatalog ? 'migraphx' : offerEngineId,
  );
  const engine = $derived(engineEntry(primaryEngineId));
  // Built-in engines (CoreML on macOS, CPU) have no downloadable flavour entry.
  const engineIsCpu = $derived(primaryEngineId === 'cpu' || !primaryEngineId);
  // An engine installed (or staged for restart) here loads when the catalog
  // step restarts the app.
  const engineDone = $derived(!engine || engine.installed);

  // Optional vendor accelerator plugin beside the core engine:
  // TensorRT-RTX beside CUDA on Windows, or AMD MIGraphX beside DirectML on Windows.
  const boostSpec = $derived.by(() => {
    if (result?.tensorrtRtx) {
      const entry = engineEntry('tensorrt-rtx');
      if (entry) {
        return {
          queueId: 'tensorrt-rtx',
          name: 'TensorRT-RTX',
          why: tr('wizard.setupTensorRtWhy'),
          entry,
        };
      }
    }
    if (result?.migraphx && result?.migraphxCatalog) {
      const entry = engineEntry('migraphx');
      if (entry) {
        return {
          queueId: 'migraphx',
          name: 'MIGraphX',
          why: tr('wizard.setupMigraphxWhy'),
          entry,
        };
      }
    }
    return null;
  });
  const boostDone = $derived(!boostSpec || boostSpec.entry.installed);

  const restartFirst = $derived(
    Boolean((engine && !engine.active) || (boostSpec && !boostSpec.entry.active)),
  );
  const vendorEngine = $derived(Boolean(result?.tensorrtRtx || result?.migraphx));
  const engineLive = $derived(engineDone && boostDone && !restartFirst);

  const activeStage = $derived(
    Math.min(visualStage, systemCheck.phase === 'done' ? CHECK_STAGES.length : systemCheck.stage),
  );
  const readPct = $derived(STAGE_PROGRESS[Math.min(activeStage, STAGE_PROGRESS.length - 1)]);

  // Map each offered model id to the Smart feature tile that controls it.
  const modelOwner = $derived.by(() => {
    const owners = new Map();
    for (const family of result?.families || []) {
      const feature = OFFER_FEATURES[family.family];
      if (!feature) continue;
      for (const id of family.models || []) {
        if (id !== SEARCH_FACES_MODEL) owners.set(id, feature);
      }
    }
    return owners;
  });

  // Always show every offered feature for vendor engines (even after a restart
  // before models finish downloading, when `engine_compile_plan` only knows the
  // graphs already on disk), merging compiled status from `plan`.
  const features = $derived.by(() => {
    if (!vendorEngine) return [];
    const offered = new Set((result?.families || []).map((family) => OFFER_FEATURES[family.family]).filter(Boolean));
    offered.add('denoise');
    offered.add('scene');
    const missingSet = new Set(result?.missingModels || []);
    const planByFeature = new Map(plan.map((item) => [item.feature, item.pending]));
    return ORDER.filter((feature) => offered.has(feature)).map((feature) => {
      const hasMissingModel = [...modelOwner.entries()].some(
        ([id, owner]) => owner === feature && missingSet.has(id),
      );
      const compiled = engineLive && !hasMissingModel && planByFeature.get(feature) === false;
      return { feature, pending: !compiled };
    });
  });

  // Models still missing for the features and options currently ticked.
  const selectedMissingModels = $derived.by(() => {
    const list = result?.missingModels || [];
    if (!features.length) return list;
    return list.filter((id) => {
      if (id === SEARCH_FACES_MODEL) return Boolean(consents.faces);
      const owner = modelOwner.get(id);
      return !owner || chosen.has(owner);
    });
  });

  const modelsDone = $derived(selectedMissingModels.length === 0);
  const modelsBytes = $derived(
    selectedMissingModels.reduce(
      (sum, id) => sum + modelDownloadBytes(id, offerEngineId, vendorEngine, Boolean(result?.migraphx)),
      0,
    ),
  );
  // The search model is downloaded here only while the content-search consent is on.
  const searchDone = $derived(!consents.embedding || Boolean(result?.searchModelReady));
  const nowBytes = $derived(
    (engineDone ? 0 : engine?.downloadBytes || 0) +
      (boostDone ? 0 : boostSpec?.entry.downloadBytes || 0) +
      modelsBytes +
      (searchDone ? 0 : SMART_SEARCH_BYTES),
  );

  const toPrepare = $derived(
    features.filter((item) => item.pending && chosen.has(item.feature)).map((item) => item.feature),
  );
  const installs = $derived(
    result
      ? [
          {
            id: 'engine',
            queueId: primaryEngineId,
            icon: 'engine',
            name: !engineIsCpu
              ? `${tr('wizard.setupEngine')}, ${ENGINE_NAMES[primaryEngineId] || primaryEngineId}`
              : tr('wizard.setupEngine'),
            why: tr(engineIsCpu ? 'wizard.setupEngineCpu' : 'wizard.setupEngineWhy'),
            size: engine?.downloadBytes && !engineDone ? formatBytes(engine.downloadBytes) : '',
            done: engineDone,
          },
          ...(boostSpec
            ? [
                {
                  id: 'boost',
                  queueId: boostSpec.queueId,
                  icon: 'boost',
                  name: boostSpec.name,
                  why: boostSpec.why,
                  size: boostSpec.entry.downloadBytes && !boostDone ? formatBytes(boostSpec.entry.downloadBytes) : '',
                  done: boostDone,
                },
              ]
            : []),
          {
            id: 'models',
            queueId: 'models',
            icon: 'models',
            name: tr('wizard.setupModels'),
            why: tr('wizard.setupModelsWhy'),
            size: selectedMissingModels.length
              ? (() => {
                  const countText =
                    selectedMissingModels.length === 1
                      ? tr('wizard.setupModelSingle')
                      : tr('wizard.setupModelsCount', { count: selectedMissingModels.length });
                  return modelsBytes ? `${countText}, ${formatBytes(modelsBytes)}` : countText;
                })()
              : '',
            done: modelsDone,
          },
          ...(consents.embedding
            ? [
                {
                  id: 'search',
                  queueId: 'search',
                  icon: 'search',
                  name: tr('wizard.setupSearch'),
                  why: tr('wizard.consentEmbeddingBody'),
                  size: searchDone ? '' : formatBytes(SMART_SEARCH_BYTES),
                  done: searchDone,
                },
              ]
            : []),
        ]
      : [],
  );

  // Platform-specific notes surfaced only when relevant to this computer.
  const platformNotes = $derived.by(() => {
    if (!result) return [];
    const notes = [];
    if (result.cudaDriver) {
      notes.push(tr('settings.checkCudaDriver', { branch: result.cudaDriver }));
    }
    if (result.migraphxCatalog && !boostDone) {
      notes.push(tr('settings.checkMigraphxCatalogNote'));
    }
    if (result.linux && primaryEngineId === 'vulkan' && !engineDone) {
      notes.push(linuxVulkanPackageHint());
    }
    return notes;
  });

  const anyBusy = $derived(installs.some((item) => queue.includes(item.queueId)));
  const remainingToQueue = $derived(
    installs.filter((item) => !item.done && !queue.includes(item.queueId)).length,
  );
  const ready = $derived(systemCheck.phase === 'done' && engineDone && boostDone && modelsDone && searchDone);

  const reducedMotion = () =>
    matchMedia('(prefers-reduced-motion: reduce)').matches || document.documentElement.dataset.motion === 'off';

  function itemState(item) {
    if (item.done) return 'done';
    if (queue[0] === item.queueId) return 'running';
    if (queue.includes(item.queueId)) return 'queued';
    if (systemCheck.errors[item.queueId]) return 'error';
    return 'idle';
  }

  function itemProgress(item) {
    return systemCheck.progress.id === item.queueId ? systemCheck.progress : null;
  }

  function itemPct(item) {
    const p = itemProgress(item);
    return p ? p.overallPct ?? p.pct : null;
  }

  function itemDetail(item) {
    const p = itemProgress(item);
    if (!p) return '';
    const parts = [];
    if (item.id === 'models' && p.modelCount > 0 && p.modelIndex > 0) {
      parts.push(`${p.modelIndex} / ${p.modelCount}`);
    } else if (p.packageCount > 1 && p.packageIndex > 0) {
      parts.push(`${p.packageIndex} / ${p.packageCount}`);
    }
    if (item.id === 'models' && p.artifact) {
      const labelKey = ARTIFACT_LABELS[p.artifact];
      parts.push(labelKey ? tr(labelKey) : p.artifact);
    }
    if (p.phase === 'verify') {
      parts.push(tr('settings.repair.verifying'));
    } else if (p.phase === 'extract') {
      parts.push(tr('wizard.setupExtracting'));
    } else if (p.total > 0) {
      parts.push(`${Math.round(p.bytes / MIB)} / ${Math.round(p.total / MIB)} MB`);
      if (p.bytesPerSecond > 0) parts.push(`${(p.bytesPerSecond / MIB).toFixed(1)} MB/s`);
    } else {
      parts.push(tr('settings.repair.downloading'));
    }
    return parts.join(', ');
  }

  function itemAriaLabel(item, state) {
    if (state === 'done') return `${item.name}, ${tr('wizard.setupReady')}`;
    if (state === 'running') {
      const detail = itemDetail(item);
      const pct = itemPct(item);
      const suffix = [detail, pct != null ? `${Math.round(pct)}%` : ''].filter(Boolean).join(', ');
      return suffix ? `${item.name}, ${suffix}` : `${item.name}, ${tr('settings.checkInstalling')}`;
    }
    if (state === 'queued') return `${item.name}, ${tr('settings.checkQueued')}`;
    if (state === 'error') return `${item.name}, ${tr('wizard.setupFailed')}, ${tr('settings.download')}`;
    return item.size
      ? `${item.name}, ${item.size}, ${tr('settings.download')}`
      : `${item.name}, ${tr('settings.download')}`;
  }

  onMount(() => {
    if (alreadyDownloading) return;
    const timers = [];
    for (let step = 1; step <= CHECK_STAGES.length; step += 1) {
      timers.push(setTimeout(() => (visualStage = step), step * STAGE_STEP_MS));
    }
    timers.push(setTimeout(() => (minElapsed = true), MIN_READ_MS));
    return () => {
      for (const timer of timers) clearTimeout(timer);
      if (fadeTimer) clearTimeout(fadeTimer);
    };
  });

  $effect(() => {
    const checkFinished = systemCheck.phase === 'done' || systemCheck.phase === 'error';
    if (viewPhase !== 'reading' || !minElapsed || !checkFinished) return;
    if (reducedMotion()) {
      viewPhase = 'revealed';
      return;
    }
    viewPhase = 'exiting';
    fadeTimer = setTimeout(() => {
      fadeTimer = null;
      viewPhase = 'revealed';
    }, FADE_OUT_MS);
  });

  $effect(() => {
    reading = !revealed;
  });
  $effect(() => {
    installing = systemCheck.phase === 'checking' || (anyBusy && remainingToQueue === 0);
  });
  $effect(() => {
    resolved = declined || (revealed && ready && !anyBusy);
  });
  $effect(() => {
    if (!revealed || ready || !nowBytes) {
      summary = '';
      return;
    }
    summary = tr('wizard.setupSummary', { size: formatBytes(nowBytes) });
  });
  $effect(() => {
    if (revealed && ready && !engineLive && toPrepare.length) {
      prepareGpuAfterRestart(toPrepare);
    }
  });
  $effect(() => {
    const faces = consents.faces;
    untrack(() => setFacesConsent(faces));
  });
  $effect(() => {
    invoke('engine_compile_plan')
      .then((list) => {
        plan = [...list].sort((a, b) => ORDER.indexOf(a.feature) - ORDER.indexOf(b.feature));
      })
      .catch(() => (plan = []));
  });
  $effect(() => {
    if (systemCheck.phase === 'idle') void runSystemCheck();
    void watchSecurityBlocks();
  });

  function startItem(id) {
    if (!revealed) return;
    const item = installs.find((entry) => entry.id === id);
    if (!item || item.done || queue.includes(item.queueId)) return;
    if (id === 'engine') installEngine(primaryEngineId);
    else if (id === 'boost' && boostSpec) installEngine(boostSpec.queueId);
    else if (id === 'search') installSearchModel();
    else installModels(selectedMissingModels);
  }

  export function start() {
    if (!revealed) return;
    askWithout = false;
    if (!result) {
      void runSystemCheck();
      return;
    }
    if (!engineDone && !queue.includes(primaryEngineId)) installEngine(primaryEngineId);
    if (boostSpec && !boostDone && !queue.includes(boostSpec.queueId)) installEngine(boostSpec.queueId);
    if (selectedMissingModels.length && !queue.includes('models')) installModels(selectedMissingModels);
    if (!searchDone && !queue.includes('search')) installSearchModel();
    if (!toPrepare.length) return;
    if (!engineLive) prepareGpuAfterRestart(toPrepare);
    else void invoke('compile_engines_now', { features: toPrepare });
  }

  export function continueWithout() {
    if (!revealed) return;
    askWithout = true;
  }

  function confirmWithout() {
    askWithout = false;
    declined = true;
  }

  function toggleFeature(feature) {
    const next = new Set(chosen);
    if (next.has(feature)) next.delete(feature);
    else next.add(feature);
    chosen = next;
  }

</script>

{#if !revealed}
  <section class="setup reading" class:exiting={viewPhase === 'exiting'}>
    <div class="machine is-reading" aria-live="polite">
      <div class="machine-head">
        <span class="art" aria-hidden="true"><ModelTaskIcon task="engine" size={36} /></span>
        <div class="machine-copy">
          <span class="kicker">{tr('wizard.setupComputer')}</span>
          <strong class="reading-title">{tr('wizard.setupChecking')}</strong>
        </div>
        <span class="reading-spin">
          <Spinner size="1.15rem" label={tr('wizard.setupChecking')} />
        </span>
      </div>

      <ol class="stages">
        {#each CHECK_STAGES as stage, index (stage)}
          <li class:done={index < activeStage} class:current={index === activeStage}>
            <span class="stage-mark" aria-hidden="true">
              {#if index < activeStage}
                <ModelTaskIcon task="done" size={14} />
              {:else}
                <span class="stage-dot"></span>
              {/if}
            </span>
            <span>{tr(stage)}</span>
          </li>
        {/each}
      </ol>
      <progress class="read-bar" value={readPct} max="100" aria-label={tr('wizard.setupChecking')}></progress>
    </div>
  </section>
{:else}
  <section class="setup revealed">
    <header class="hero">
      <div class="intro">
        <h3 class="headline">{tr('wizard.setupTitle')}</h3>
        <p class="lead">{tr('wizard.setupLead')}</p>
      </div>

      <div class="machine" aria-live="polite">
        <div class="machine-head">
          <span class="art" aria-hidden="true"><ModelTaskIcon task="engine" size={32} /></span>
          <div class="machine-copy">
            <span class="kicker">{tr('wizard.setupComputer')}</span>
            {#if result}
              <strong>{result.gpu || tr('wizard.setupNoGpu')}</strong>
              <span class="specs">
                {formatBytes(result.memory.ramBytes)} RAM{#if result.memory.gpuBytes}, {formatBytes(result.memory.gpuBytes)} VRAM{/if}
              </span>
            {:else}
              <strong>{tr('wizard.setupNoGpu')}</strong>
            {/if}
          </div>
        </div>
      </div>
    </header>

    {#if securityBlocks.list.length}
      <div class="blocks"><SecurityBlocks {tr} /></div>
    {/if}

    {#if result}
      <div class="installs">
        {#each installs as item (item.id)}
          {@const state = itemState(item)}
          {@const pct = itemPct(item)}
          {@const detail = state === 'running' ? itemDetail(item) : ''}
          <button
            type="button"
            class="install"
            class:done={state === 'done'}
            class:running={state === 'running'}
            class:queued={state === 'queued'}
            class:failed={state === 'error'}
            disabled={state === 'done' || state === 'running' || state === 'queued'}
            aria-busy={state === 'running' || state === 'queued'}
            aria-label={itemAriaLabel(item, state)}
            onclick={() => startItem(item.id)}
          >
            <span class="glyph" aria-hidden="true"><ModelTaskIcon task={item.icon} size={22} /></span>
            <span class="what">
              <strong>{item.name}</strong>
              {#if detail}
                <span class="detail">{detail}</span>
              {:else}
                <span>{item.why}</span>
              {/if}
            </span>
            <span class="meta">
              {#if state === 'error'}
                <span class="status-error">{tr('wizard.setupFailed')}</span>
              {:else if state === 'queued'}
                <span class="status-queued">{tr('settings.checkQueued')}</span>
              {:else if item.size && state !== 'running'}
                <span class="size">{item.size}</span>
              {/if}
            </span>
            <span class="mark" aria-hidden="true">
              {#if state === 'running'}
                {#if pct != null}
                  <span class="pct">{Math.round(pct)}%</span>
                {:else}
                  <Spinner size="1rem" label={tr('settings.checkInstalling')} />
                {/if}
              {:else if state === 'queued'}
                <Spinner size="0.9rem" label={tr('settings.checkQueued')} />
              {:else if state === 'done'}
                <span class="badge done"><ModelTaskIcon task="done" size={16} /></span>
              {:else}
                <span class="badge"><ModelTaskIcon task="download" size={16} /></span>
              {/if}
            </span>
            {#if state === 'running'}
              {#if pct != null}
                <progress class="install-bar" value={pct} max="100"></progress>
              {:else}
                <span class="indeterminate" aria-hidden="true"><span class="indeterminate-fill"></span></span>
              {/if}
            {:else if state === 'queued'}
              <span class="indeterminate queued-bar" aria-hidden="true"><span class="indeterminate-fill"></span></span>
            {/if}
          </button>
        {/each}
      </div>

      {#if platformNotes.length}
        <div class="notes">
          {#each platformNotes as note (note)}
            <p class="note">{note}</p>
          {/each}
        </div>
      {/if}

      <div class="split" class:single={!features.length}>
        {#if features.length}
          <section class="group">
            <div class="group-head">
              <h4 class="kicker">{tr('wizard.setupCompile')}</h4>
              <p class="hint">{tr(engineLive ? 'wizard.setupCompileNow' : 'wizard.setupCompileWhy')}</p>
            </div>
            <div class="features">
              {#each features as item (item.feature)}
                {@const checked = chosen.has(item.feature) || !item.pending}
                <div class="feature" class:on={chosen.has(item.feature) && item.pending} class:ready={!item.pending}>
                  <button
                    type="button"
                    class="pick"
                    role="checkbox"
                    aria-checked={checked}
                    disabled={!item.pending}
                    onclick={() => toggleFeature(item.feature)}
                  >
                    <span class="glyph" aria-hidden="true"><ModelTaskIcon task={FEATURES[item.feature]?.icon || item.feature} size={18} /></span>
                    <span class="label">
                      <span class="name">{tr(FEATURES[item.feature]?.label || item.feature)}</span>
                      {#if !item.pending}
                        <span class="tag ready-tag">{tr('wizard.setupReady')}</span>
                      {:else if ESSENTIAL.has(item.feature)}
                        <span class="tag">{tr('wizard.setupEssential')}</span>
                      {/if}
                    </span>
                    <span class="check" class:checked class:ready={!item.pending} aria-hidden="true">
                      {#if checked}
                        <ModelTaskIcon task="done" size={13} />
                      {/if}
                    </span>
                  </button>
                  <Tooltip text={tr(`wizard.setupInfo.${item.feature}`)} delay={150}>
                    <button type="button" class="info" aria-label={tr(`wizard.setupInfo.${item.feature}`)}>
                      <ModelTaskIcon task="info" size={15} />
                    </button>
                  </Tooltip>
                </div>
              {/each}
            </div>
          </section>
        {/if}

        <section class="group">
          <div class="group-head">
            <h4 class="kicker">{tr('wizard.setupOptional')}</h4>
            <p class="hint">{tr('wizard.setupOptionalHint')}</p>
          </div>
          <div class="options">
            <button type="button" class="option" class:on={consents.embedding} role="checkbox" aria-checked={consents.embedding} onclick={() => onconsent?.('embedding', !consents.embedding)}>
              <span class="glyph" aria-hidden="true"><ModelTaskIcon task="search" size={18} /></span>
              <span class="what"><strong>{tr('wizard.setupSearch')}</strong><span>{tr('wizard.setupSearchWhy')}</span></span>
              <span class="check" class:checked={consents.embedding} aria-hidden="true">
                {#if consents.embedding}<ModelTaskIcon task="done" size={13} />{/if}
              </span>
            </button>
            <button type="button" class="option" class:on={consents.faces} role="checkbox" aria-checked={consents.faces} onclick={() => onconsent?.('faces', !consents.faces)}>
              <span class="glyph" aria-hidden="true"><ModelTaskIcon task="people" size={18} /></span>
              <span class="what"><strong>{tr('wizard.setupFaces')}</strong><span>{tr('wizard.setupFacesWhy')}</span></span>
              <span class="check" class:checked={consents.faces} aria-hidden="true">
                {#if consents.faces}<ModelTaskIcon task="done" size={13} />{/if}
              </span>
            </button>
            <button type="button" class="option" class:on={updateCheck.on} role="checkbox" aria-checked={updateCheck.on} onclick={() => setUpdateChecks(!updateCheck.on)}>
              <span class="glyph" aria-hidden="true"><ModelTaskIcon task="download" size={18} /></span>
              <span class="what"><strong>{tr('wizard.setupUpdates')}</strong><span>{tr('wizard.setupUpdatesWhy')}</span></span>
              <span class="check" class:checked={updateCheck.on} aria-hidden="true">
                {#if updateCheck.on}<ModelTaskIcon task="done" size={13} />{/if}
              </span>
            </button>
          </div>
        </section>
      </div>

      {#if ready}
        <p class="all-ready"><ModelTaskIcon task="done" size={18} />{tr('wizard.setupAllReady')}</p>
      {/if}
    {/if}

    {#if askWithout}
      <div class="without" role="alert">
        <p>{tr('wizard.setupWithoutBody')}</p>
        <Button variant="secondary" size="sm" onclick={confirmWithout}>{tr('wizard.setupWithoutConfirm')}</Button>
      </div>
    {/if}
  </section>
{/if}

<style>
  .setup {
    box-sizing: border-box;
    display: grid;
    align-content: start;
    gap: var(--space-lg);
    width: min(100%, 88rem);
    min-height: 100%;
    margin: 0 auto;
    padding: var(--space-md) var(--space-xl) var(--space-lg);
  }
  .setup.reading {
    align-content: center;
    justify-items: center;
    transition: opacity var(--dur-out) var(--ease-out);
  }
  .setup.reading.exiting {
    opacity: 0;
  }
  .setup.revealed {
    animation: setup-fade-in var(--dur-fade) var(--ease-out) both;
  }

  /* ── Hero & Machine card ─────────────────────────────────────────────── */
  .hero {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--space-xl);
    width: 100%;
  }
  .headline {
    margin: 0 0 var(--space-sm);
    color: var(--primary);
    font: 800 min(calc(var(--fs-xl) * 2.8 - 2px), 6.4vh) / 1 var(--sans);
    letter-spacing: var(--track-dense);
    text-transform: uppercase;
  }
  .lead {
    max-width: 54ch;
    margin: 0;
    color: var(--text);
    font: var(--fs-md) / 1.55 var(--sans);
  }

  .machine {
    display: grid;
    gap: var(--space-md);
    min-width: 22rem;
    padding: var(--space-md) var(--space-lg) var(--space-md) var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--panel-glow), var(--bg-subtle);
  }
  .machine.is-reading {
    width: min(100%, 34rem);
    min-width: 0;
    padding: var(--space-xl);
    border-color: var(--border-light);
    animation: setup-fade-in var(--dur-fade) var(--ease-out) both;
  }
  .machine-head {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    column-gap: var(--space-md);
  }
  .machine-copy {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .art {
    display: inline-grid;
    place-items: center;
    width: calc(var(--space-xl) * 1.65);
    height: calc(var(--space-xl) * 1.65);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    color: var(--text-bright);
  }
  .is-reading .art {
    width: calc(var(--space-xl) * 1.9);
    height: calc(var(--space-xl) * 1.9);
    border-color: var(--border-light);
  }
  .reading-spin {
    display: inline-grid;
    place-items: center;
    color: var(--text-muted);
  }
  .kicker {
    margin: 0;
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .machine strong {
    color: var(--text-bright);
    font: 600 var(--fs-lg) / 1.25 var(--sans);
  }
  .machine .reading-title {
    font: 600 var(--fs-xl) / 1.25 var(--sans);
  }
  .specs {
    color: var(--text-muted);
    font: var(--fs-sm) / 1.4 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  /* ── Reading stages ──────────────────────────────────────────────────── */
  .stages {
    display: grid;
    gap: var(--space-xs);
    margin: 0;
    padding: var(--space-md) 0 0;
    border-top: 1px solid var(--border);
    list-style: none;
  }
  .stages li {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    color: var(--text-muted);
    font: var(--fs-sm) / 1.45 var(--mono);
    opacity: 0.55;
    transition:
      color var(--dur-base) var(--ease-out),
      opacity var(--dur-base) var(--ease-out);
  }
  .stages li.done {
    color: var(--text);
    opacity: 1;
  }
  .stages li.current {
    color: var(--text-bright);
    opacity: 1;
  }
  .stage-mark {
    display: inline-grid;
    place-items: center;
    width: 1rem;
    height: 1rem;
    flex: none;
    color: var(--text-bright);
  }
  .stage-dot {
    width: 0.35rem;
    height: 0.35rem;
    border-radius: 50%;
    background: var(--border-light);
  }
  /* The current stage's dot pulses as an animated image (styles/loops.css). */
  .stages li.current .stage-dot {
    background-color: transparent;
    background-position: center;
    background-repeat: no-repeat;
    background-size: 100% 100%;
  }
  .read-bar,
  .install-bar {
    -webkit-appearance: none;
    appearance: none;
    grid-column: 1 / -1;
    width: 100%;
    height: 3px;
    border: 0;
    border-radius: var(--radius-pill);
    background: var(--border);
    overflow: hidden;
  }
  .read-bar {
    height: 2px;
  }
  .read-bar::-webkit-progress-bar,
  .install-bar::-webkit-progress-bar {
    background: var(--border);
    border-radius: var(--radius-pill);
  }
  .read-bar::-webkit-progress-value,
  .install-bar::-webkit-progress-value {
    background: var(--text);
    border-radius: var(--radius-pill);
    transition: width var(--dur-morph) var(--ease-out);
  }
  .read-bar::-moz-progress-bar,
  .install-bar::-moz-progress-bar {
    background: var(--text);
    border-radius: var(--radius-pill);
  }
  .install-bar::-webkit-progress-value {
    background: var(--text-bright);
  }
  .install-bar::-moz-progress-bar {
    background: var(--text-bright);
  }

  /* ── Install strip ───────────────────────────────────────────────────── */
  .installs {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(17rem, 1fr));
    gap: var(--space-md);
  }
  .install {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-sm);
    width: 100%;
    padding: var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--panel-glow), var(--bg-subtle);
    color: var(--text);
    font-family: var(--sans);
    font-weight: 400;
    text-align: left;
    text-transform: none;
    letter-spacing: normal;
    cursor: pointer;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover),
      transform var(--dur-press) var(--ease-out);
  }
  .install:hover:not(:disabled) {
    border-color: var(--border-light);
    background: var(--panel-glow), var(--surface-hover);
  }
  .install:focus-visible {
    outline: none;
    border-color: var(--text-muted);
    box-shadow: var(--focus-ring);
  }
  .install:disabled {
    opacity: 1;
    cursor: default;
  }
  .install.running,
  .install.queued {
    border-color: var(--border-light);
    background: var(--panel-glow), var(--surface-hover);
    cursor: progress;
  }
  .install.failed {
    border-color: var(--error-border);
  }
  .install .glyph {
    color: var(--text);
  }
  .install:hover:not(:disabled) .glyph,
  .install.running .glyph {
    color: var(--text-bright);
  }
  .install.done .glyph {
    color: var(--text-muted);
  }
  .detail {
    overflow: hidden;
    color: var(--text);
    font: var(--fs-xs) / 1.45 var(--mono);
    font-variant-numeric: tabular-nums;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    white-space: nowrap;
  }
  .size,
  .status-queued,
  .status-error,
  .pct {
    font: var(--fs-xs) / 1.2 var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .size,
  .status-queued {
    color: var(--text-muted);
  }
  .status-error {
    color: var(--error);
  }
  .pct {
    color: var(--text-bright);
    font-weight: 600;
  }
  .mark {
    display: inline-grid;
    place-items: center;
    min-width: 2.25rem;
    color: var(--text-muted);
  }
  .badge {
    display: inline-grid;
    place-items: center;
    width: 2rem;
    height: 2rem;
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-elevated);
    color: var(--text);
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover);
  }
  .install:hover:not(:disabled) .badge {
    border-color: var(--text-bright);
    background: var(--surface-glint-strong);
    color: var(--text-bright);
  }
  .install.failed .badge {
    border-color: var(--error-border);
    color: var(--error);
  }
  .badge.done {
    border-color: var(--border-light);
    background: var(--surface-glint-strong);
    color: var(--text-bright);
  }
  .indeterminate {
    position: relative;
    grid-column: 1 / -1;
    width: 100%;
    height: 3px;
    border-radius: var(--radius-pill);
    background: var(--border);
    overflow: hidden;
  }
  .indeterminate-fill {
    position: absolute;
    inset: 0 auto 0 0;
    width: 34%;
    border-radius: var(--radius-pill);
    background: var(--text-bright);
    animation: indeterminate-slide var(--dur-slow) var(--ease-in-out) var(--loop);
  }
  .queued-bar .indeterminate-fill {
    background: var(--text-muted);
    opacity: 0.55;
  }
  .notes {
    display: grid;
    gap: var(--space-2xs);
  }
  .note {
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--mono);
  }

  /* ── Shared text & icons ─────────────────────────────────────────────── */
  .glyph {
    display: inline-grid;
    place-items: center;
    flex: none;
    color: var(--text-muted);
    transition: color var(--dur-fast) var(--ease-hover);
  }
  .what {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .what strong {
    color: var(--text-bright);
    font: 600 var(--fs-sm) / 1.3 var(--sans);
  }
  .what span {
    color: var(--text-muted);
    font: var(--fs-xs) / 1.45 var(--sans);
  }

  /* ── Lower two-column split ──────────────────────────────────────────── */
  .split {
    display: grid;
    grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr);
    gap: var(--space-xl);
  }
  .split.single {
    grid-template-columns: 1fr;
  }
  .group {
    display: grid;
    align-content: start;
    gap: var(--space-md);
  }
  .group-head {
    display: grid;
    gap: var(--space-2xs);
  }
  .hint {
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-sm) / 1.45 var(--sans);
  }

  /* ── Smart features grid (2x4) ───────────────────────────────────────── */
  .features {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-sm);
  }
  .feature {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    min-height: 4rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }
  .feature:hover {
    border-color: var(--text-muted);
  }
  .feature.on {
    border-color: var(--border-light);
    background: var(--surface-hover);
  }
  .feature.on:hover {
    border-color: var(--text-muted);
  }
  .feature.on .glyph,
  .feature.ready .glyph {
    color: var(--text-bright);
  }
  .pick,
  .option {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    min-width: 0;
    padding: var(--space-sm) var(--space-sm) var(--space-sm) var(--space-md);
    border: 0;
    background: transparent;
    color: var(--text);
    font-family: var(--sans);
    font-weight: 400;
    text-align: left;
    text-transform: none;
    letter-spacing: normal;
    cursor: pointer;
  }
  .pick {
    height: 100%;
    padding-right: var(--space-2xs);
  }
  .pick:disabled {
    opacity: 1;
    cursor: default;
  }
  .label {
    display: grid;
    flex: 1;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    font: 500 var(--fs-sm) / 1.25 var(--sans);
    text-overflow: ellipsis;
    white-space: nowrap;
    transition: color var(--dur-fast) var(--ease-hover);
  }
  .feature.on .name,
  .feature.ready .name {
    color: var(--text-bright);
  }
  .tag {
    color: var(--text-muted);
    font: var(--fs-3xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .ready-tag {
    color: var(--text-bright);
  }
  .check {
    display: inline-grid;
    place-items: center;
    flex: none;
    width: 1.15rem;
    height: 1.15rem;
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
  .check.checked,
  .check.ready {
    border-color: var(--text-muted);
    background: var(--surface-glint-strong);
    color: var(--text-bright);
    opacity: 1;
  }
  .info {
    display: inline-grid;
    place-items: center;
    width: 1.9rem;
    height: 1.9rem;
    margin-right: var(--space-2xs);
    padding: 0;
    border: 0;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: help;
  }
  .info:hover,
  .info:focus-visible {
    outline: none;
    color: var(--text-bright);
    box-shadow: var(--focus-ring);
  }

  /* ── Enhance your experience column ──────────────────────────────────── */
  .options {
    display: grid;
    gap: var(--space-sm);
  }
  .split.single .options {
    grid-template-columns: repeat(auto-fit, minmax(18rem, 1fr));
  }
  .option {
    align-items: flex-start;
    padding: var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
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
  .option .what {
    flex: 1;
  }
  .option .what strong {
    color: var(--text);
  }
  .option.on .what strong,
  .option.on .glyph {
    color: var(--text-bright);
  }
  .option .glyph,
  .option .check {
    margin-top: var(--space-3xs);
  }
  .pick:focus-visible,
  .option:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .option:focus-visible {
    border-color: var(--text-muted);
  }

  /* ── Ready / Continue without ────────────────────────────────────────── */
  .all-ready {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    margin: 0;
    color: var(--text-bright);
    font: var(--fs-sm) / 1.4 var(--mono);
  }
  .blocks {
    margin: 0;
  }
  .without {
    display: flex;
    align-items: center;
    gap: var(--space-md);
    padding: var(--space-md);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }
  .without p {
    flex: 1;
    margin: 0;
    color: var(--text);
    font: var(--fs-sm) / 1.5 var(--sans);
  }

  @keyframes setup-fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }
  @keyframes indeterminate-slide {
    0% {
      transform: translateX(-100%);
    }
    100% {
      transform: translateX(300%);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .setup.revealed,
    .machine.is-reading,
    .indeterminate-fill {
      animation: none;
    }
    .setup.reading,
    .install,
    .badge,
    .feature,
    .option,
    .check,
    .glyph,
    .name,
    .stages li {
      transition: none;
    }
  }

  @media (max-width: 72rem) {
    .hero,
    .split {
      grid-template-columns: 1fr;
    }
    .machine {
      min-width: 0;
    }
  }
  @media (max-width: 40rem) {
    .features {
      grid-template-columns: 1fr;
    }
  }
</style>
