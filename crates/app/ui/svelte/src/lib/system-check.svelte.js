// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

import {
  DEFAULT_SETTINGS,
  invoke,
  isLinuxSystem,
  listen,
  formatInstallProgress,
  setFooterStatus,
  showToast,
  t,
} from './settings-bridge.js';
import { announceDownload } from './jobs-store.svelte.js';

// The check reads real status, but takes a deliberate few seconds and walks
// through named stages: the recommendation lands as a considered answer, not
// a flash of numbers.
const STAGE_MS = 1100;
export const CHECK_STAGES = [
  'settings.checkStageGpu',
  'settings.checkStageEngines',
  'settings.checkStageModels',
  'settings.checkStageSetup',
];

const ENGINE_INSTALL = {
  cuda: 'download_cuda_runtime',
  migraphx: 'download_migraphx_runtime',
  vulkan: 'setup_acceleration_runtime',
  directml: 'download_directml_runtime',
  'tensorrt-rtx': 'download_tensorrt_rtx_runtime',
};

// CUDA and TensorRT-RTX (NVIDIA), DirectML (Microsoft) and CoreML (Apple,
// `metal` in the engine order) ship closed binaries; Vulkan/WebGPU and the CPU
// path are open source. Free-software users can keep to the latter.
export const PROPRIETARY_ENGINES = new Set(['cuda', 'tensorrt-rtx', 'directml', 'metal']);
const OSS_ONLY_KEY = 'redlnx.ossOnly';

// ArcFace R50 (InsightFace weights, non-commercial research only): offered
// only to who saves faces for search, and never under the open-source licences.
const NON_COMMERCIAL_MODELS = new Set(['arcface-r50']);

// Download sizes (bytes) matching FEATURE_MODEL_ASSETS in
// crates/app-commands-workflow/src/tauri_commands/settings.rs, grouped by
// ModelFile::serves variant so the setup total reflects the exact engine.
const MODEL_FILE_BYTES = {
  geocalib: { every: 116_477_360, trt: 58_530_538 },
  'depth-anything-v2-small': { every: 50_563_960, trt: 50_629_440 },
  'zim-vitb': { every: 180_599_160 + 19_330_440 },
  'birefnet-general': { notWebGpu: 489_666_272, webGpu: 488_532_602 },
  'birefnet-matting': { notWebGpu: 637_311_566, webGpu: 638_219_951, trt: 637_909_473 },
  'birefnet-hr-matting': { every: 541_359_698 },
  'upernet-sky': { every: 466_648_771 },
  'face-parts-resnet18': { every: 53_204_968, trt: 26_623_731 },
  'arcface-r50': { every: 87_202_009 },
  'birefnet-lite-512': { every: 181_171_019 },
  'vitmatte-small': { every: 104_043_570 },
  'vitmatte-base': { every: 387_371_620 },
  'birefnet-lite': { every: 114_538_787 },
  'birefnet-dynamic-512': { every: 478_583_534 },
  rvm: { every: 14_975_696 },
  modnet: { every: 25_961_503 },
  'efficient-sam': { every: 48_312_857 },
};

// Smart Search (SigLIP 2), downloaded by the setup while its consent is on.
export const SMART_SEARCH_BYTES = Math.round(3.5 * 1024 * 1024 * 1024);

export function modelDownloadBytes(id, engine, vendorGraphs = false, migraphx = false) {
  const entry = MODEL_FILE_BYTES[id];
  if (!entry) return 0;
  let bytes = entry.every || 0;
  if (vendorGraphs) bytes += entry.trt || 0;
  if (engine === 'metal') {
    bytes += (entry.webGpu || 0) + (entry.notWebGpu || 0);
  } else if (engine === 'vulkan') {
    bytes += entry.webGpu || 0;
    if (migraphx) bytes += entry.notWebGpu || 0;
  } else {
    bytes += entry.notWebGpu || 0;
  }
  return bytes;
}

const EMPTY_PROGRESS = {
  id: '',
  pct: null,
  overallPct: null,
  phase: '',
  artifact: '',
  packageIndex: 0,
  packageCount: 0,
  modelIndex: 0,
  modelCount: 0,
  bytes: 0,
  total: 0,
  bytesPerSecond: 0,
};

export const systemCheck = $state({
  phase: 'idle',
  stage: 0,
  result: null,
  ossOnly: localStorage.getItem(OSS_ONLY_KEY) === '1',
  jobs: { engine: 'idle', models: 'idle', camera: 'idle' },
  // Ordered item ids currently running ([0]) or waiting ([1..]) in the queue.
  queue: [],
  // Live progress of queue[0] emitted by `runtime-install-progress`.
  progress: { ...EMPTY_PROGRESS },
  // Per-item failure flags, cleared on retry.
  errors: {},
  // The faces consent the onboarding holds before it is saved; null reads
  // the saved profile.
  faces: null,
  // The onboarding holds the restart offer until it closes: a restart in the
  // middle of it would drop its answers.
  restartHeld: false,
  restartDue: false,
});

export function setOssOnly(on) {
  systemCheck.ossOnly = on;
  localStorage.setItem(OSS_ONLY_KEY, on ? '1' : '0');
  if (systemCheck.phase === 'done') void refresh();
}

// The backend weighs the machine (get_hardware_offer): its engine, the room
// the models get there and per family the model that fits.
function recommend(system, runtime, models, camera, offer, faces) {
  const engines = runtime?.engines || [];
  const active = engines.find((engine) => engine.engine !== 'cpu' && engine.installed && engine.loadedCore);
  const install = runtime?.recommendedInstall || null;
  const fetched = (id) => faces || !NON_COMMERCIAL_MODELS.has(id);
  const families = offer.families.map((family) => ({ ...family, models: family.models.filter(fetched) }));
  const offered = new Set(families.flatMap((family) => family.models));
  const wanted = (models?.models || []).filter((model) => offered.has(model.id));
  return {
    gpu: String(system?.gpu_info || '').split(' (')[0],
    linux: isLinuxSystem(system),
    engine: offer.engine,
    tensorrtRtx: Boolean(offer.tensorrtRtx),
    migraphx: Boolean(offer.migraphx),
    // Windows: AMD's plugin through Windows ML's catalog, a closed binary.
    migraphxCatalog: Boolean(offer.migraphxCatalog),
    // The NVIDIA driver branch that would move this machine to CUDA.
    cudaDriver: offer.cudaDriver ?? null,
    engineReady:
      active?.engine === offer.engine ||
      !install ||
      Boolean(engines.find((item) => item.engine === offer.engine)?.pendingRestart),
    engines: engines
      .filter((item) => item.engine !== 'cpu' && ENGINE_INSTALL[item.engine])
      .map((item) => ({
        id: item.engine,
        // Staged under `.pending/` counts as installed for this session: the
        // next start promotes it without downloading again.
        installed: Boolean(item.installed || item.pendingRestart),
        pendingRestart: Boolean(item.pendingRestart),
        active: Boolean(item.loadedCore),
        downloadBytes: item.downloadBytes ?? null,
      })),
    licenses: [...new Set(wanted.filter((model) => !NON_COMMERCIAL_MODELS.has(model.id)).map((model) => model.license).filter(Boolean))],
    tier: offered.has('birefnet-general') ? 'quality' : 'light',
    families,
    space: offer.space,
    modelsTotal: wanted.length,
    missingModels: offer.missingModels.filter(fetched),
    searchModelReady: Boolean(models?.searchModelReady),
    cameraLooks: camera?.installedLookCount || 0,
    // The share RedLnx proposes and takes unless changed in Settings.
    memory: {
      share: DEFAULT_SETTINGS.memoryPercent,
      ramBytes: (system?.total_ram_mb || 0) * 1024 * 1024,
      gpuBytes: system?.gpu_memory_mb == null ? null : system.gpu_memory_mb * 1024 * 1024,
    },
  };
}

// Free-software only weighs the machine on WebGPU when its engine is closed.
async function readOffer() {
  const offer = await invoke('get_hardware_offer');
  return systemCheck.ossOnly && PROPRIETARY_ENGINES.has(offer.engine)
    ? invoke('get_hardware_offer', { engine: 'vulkan' })
    : offer;
}

// A profile that cannot be read holds no consent to save faces.
async function readFacesConsent() {
  if (systemCheck.faces !== null) return systemCheck.faces;
  const profile = await invoke('load_user_profile').catch(() => null);
  return Boolean(profile?.onboarding?.ingestConsents?.faces);
}

async function readStatus() {
  const [system, runtime, models, camera, offer, faces] = await Promise.all([
    invoke('get_system_info'),
    invoke('get_runtime_status'),
    invoke('get_feature_model_status'),
    invoke('get_camera_profile_assets_status').catch(() => null),
    readOffer(),
    readFacesConsent(),
  ]);
  return recommend(system, runtime, models, camera, offer, faces);
}

// The onboarding's faces answer, read again when it changes.
export function setFacesConsent(faces) {
  if (systemCheck.faces === faces) return;
  systemCheck.faces = faces;
  if (systemCheck.phase === 'done') void refresh();
}

// A runtime installed here or in Settings activates at the next start: one
// offer to restart, kept until acted on or dismissed.
export function offerRuntimeRestart() {
  showToast(t('settings.runtimeRestartBody'), 'success', {
    title: t('settings.runtimeRestartTitle'),
    persistent: true,
    action: t('settings.runtimeRestartNow'),
    onaction: () => invoke('restart_app').catch((error) => showToast(String(error), 'error', { persistent: true })),
  });
}

export function holdRuntimeRestart() {
  systemCheck.restartHeld = true;
}

export function releaseRuntimeRestart() {
  systemCheck.restartHeld = false;
  if (!systemCheck.restartDue) return;
  systemCheck.restartDue = false;
  offerRuntimeRestart();
}

export async function runSystemCheck() {
  if (systemCheck.phase === 'checking') return;
  systemCheck.phase = 'checking';
  systemCheck.stage = 0;
  const reading = readStatus();
  for (let stage = 1; stage <= CHECK_STAGES.length; stage += 1) {
    await new Promise((resolve) => setTimeout(resolve, STAGE_MS));
    systemCheck.stage = stage;
  }
  try {
    systemCheck.result = await reading;
    systemCheck.phase = 'done';
  } catch (error) {
    systemCheck.phase = 'error';
    showToast(String(error), 'error');
  }
}

async function refresh() {
  systemCheck.result = await readStatus().catch(() => systemCheck.result);
}

// Installs run one after another (they share one progress event) and outlive
// the screen that started them: the footer carries the progress.
let queue = Promise.resolve();
const jobOfItem = new Map();

function enqueue(job, itemId, label, run, onDone = null, meta = {}) {
  if (systemCheck.queue.includes(itemId)) return queue;
  jobOfItem.set(itemId, job);
  const clearedErrors = { ...systemCheck.errors };
  delete clearedErrors[itemId];
  systemCheck.errors = clearedErrors;
  systemCheck.queue = [...systemCheck.queue, itemId];
  if (systemCheck.jobs[job] !== 'running') {
    systemCheck.jobs = { ...systemCheck.jobs, [job]: 'queued' };
  }
  queue = queue.then(async () => {
    const modelCount = meta.modelCount || 0;
    const seenArtifacts = new Set();
    systemCheck.jobs = { ...systemCheck.jobs, [job]: 'running' };
    systemCheck.progress = { ...EMPTY_PROGRESS, id: itemId, modelCount };
    setFooterStatus(t(label), 'working', { indeterminate: true });
    announceDownload(label);
    const unlisten = await listen('runtime-install-progress', (event) => {
      const raw = event.payload || {};
      const next = formatInstallProgress(raw);
      if (modelCount && next.artifact) seenArtifacts.add(next.artifact);
      const pct = next.indeterminate ? null : next.pct;
      const pkgIdx = next.packageIndex || 0;
      const pkgCnt = next.packageCount || 0;
      let overallPct = pct;
      if (pkgCnt > 1 && pkgIdx >= 1) {
        const part =
          next.phase === 'verify' || next.phase === 'extract' || next.phase === 'pending'
            ? 0.98
            : pct != null
              ? pct / 100
              : 0;
        overallPct = Math.min(100, Math.round(((pkgIdx - 1 + part) / pkgCnt) * 100));
      }
      systemCheck.progress = {
        id: itemId,
        pct,
        overallPct,
        phase: next.phase,
        artifact: next.artifact,
        packageIndex: pkgIdx,
        packageCount: pkgCnt,
        modelIndex: seenArtifacts.size,
        modelCount,
        bytes: Number(raw.bytes) || 0,
        total: Number(raw.total) || 0,
        bytesPerSecond: Number(raw.bytesPerSecond) || 0,
      };
      setFooterStatus(next.text ? `${t(label)} - ${next.text}` : t(label), 'working', {
        progress: overallPct ?? next.pct,
        indeterminate: overallPct == null && next.indeterminate,
      });
    }).catch(() => null);
    let outcome = 'done';
    try {
      await run();
      setFooterStatus(t('settings.installed'), 'success', { autoResetMs: 4000 });
      onDone?.();
    } catch (error) {
      outcome = 'error';
      systemCheck.errors = { ...systemCheck.errors, [itemId]: true };
      setFooterStatus(t('settings.runtimeSetupFailed'), 'error', { autoResetMs: 4000 });
      showToast(String(error), 'error', { persistent: true });
    } finally {
      unlisten?.();
      announceDownload(null);
      await refresh();
      const remaining = systemCheck.queue.filter((entry) => entry !== itemId);
      jobOfItem.delete(itemId);
      systemCheck.queue = remaining;
      if (systemCheck.progress.id === itemId) systemCheck.progress = { ...EMPTY_PROGRESS };
      const moreForJob = remaining.some((entry) => jobOfItem.get(entry) === job);
      systemCheck.jobs = { ...systemCheck.jobs, [job]: moreForJob ? 'queued' : outcome };
    }
  });
  return queue;
}

export function installEngine(engine = systemCheck.result?.engine) {
  const command = ENGINE_INSTALL[engine];
  if (!command) return null;
  return enqueue('engine', engine, 'settings.installingRuntime', () => invoke(command), () => {
    if (systemCheck.restartHeld) systemCheck.restartDue = true;
    else offerRuntimeRestart();
  });
}

export function installModels(requestedIds = null) {
  const modelIds = requestedIds ?? systemCheck.result?.missingModels ?? [];
  if (!modelIds.length) return null;
  const engine = systemCheck.result?.engine;
  return enqueue(
    'models',
    'models',
    'settings.featureModels',
    () => invoke('download_feature_models', { modelIds, engine }),
    null,
    { modelCount: modelIds.length },
  );
}

export function installSearchModel() {
  return enqueue('search', 'search', 'settings.searchModel', () => invoke('download_search_model'));
}

// The setup's GPU preparation when an engine installed there loads only at
// the next start: kept until then, started once by the wizard after it.
const GPU_PREPARATION_KEY = 'redlnx.setup.compile';

export function prepareGpuAfterRestart(features) {
  localStorage.setItem(GPU_PREPARATION_KEY, JSON.stringify(features));
}

export function resumeGpuPreparation() {
  const saved = localStorage.getItem(GPU_PREPARATION_KEY);
  if (!saved) return;
  localStorage.removeItem(GPU_PREPARATION_KEY);
  let features = [];
  try {
    features = JSON.parse(saved);
  } catch (_) {
    return;
  }
  if (Array.isArray(features) && features.length) {
    invoke('compile_engines_now', { features }).catch((error) => showToast(String(error), 'error', { persistent: true }));
  }
}

export function installCameraLooks() {
  return enqueue('camera', 'camera', 'settings.downloadCameraLooks', () => invoke('download_camera_looks'));
}

// What security software or an OS policy refused, and the sidecars not
// written: the backend's list (command_support::security_block), with the OS
// that picks the fix steps.
export const securityBlocks = $state({ list: [], os: '' });
let watching = null;

const blockKey = (block) => `${block.feature}:${block.kind}:${block.scope ?? ''}`;

// The OS steps that allow RedLnx past what refused it: a read-only place, a
// plain failure, a file that did not read and one that is gone have none.
const NO_FIX = new Set(['failed', 'read-only', 'unreadable', 'missing']);
export const securityFixKey = (block) =>
  block && securityBlocks.os && !NO_FIX.has(block.kind) ? `jobs.security.fix.${securityBlocks.os}.${block.kind}` : '';

// What a newly listed entry says, the strongest first: a refusal, a file set
// aside, an installed file gone, a write the place could not take (read-only,
// failed), not a block.
const TOAST_KEYS = ['jobs.security.blocked', 'jobs.security.setAside', 'jobs.security.missing', 'jobs.security.notWritten'];
const toastRank = (kind) => ({ unreadable: 1, missing: 2, 'read-only': 3, failed: 3 })[kind] ?? 0;

// One toast per feature newly listed: a batch over many read-only folders,
// or the owed sidecars listed again at start, says it once; System status
// lists every entry.
function takeBlocks(list) {
  const known = new Set(securityBlocks.list.map(blockKey));
  const ranks = new Map();
  for (const block of list.filter((entry) => !known.has(blockKey(entry)))) {
    ranks.set(block.feature, Math.min(ranks.get(block.feature) ?? TOAST_KEYS.length - 1, toastRank(block.kind)));
  }
  for (const [feature, rank] of ranks) {
    showToast(t(TOAST_KEYS[rank], { feature: t(`jobs.security.feature.${feature}`) }), 'warning', { persistent: true });
  }
  securityBlocks.list = list;
}

export function watchSecurityBlocks() {
  watching ??= Promise.all([invoke('security_blocks'), invoke('get_system_info'), listen('security-blocks', (event) => takeBlocks(event.payload))])
    .then(([list, system]) => {
      securityBlocks.os = String(system?.os || '').toLowerCase();
      takeBlocks(list);
    })
    .catch((error) => {
      watching = null;
      showToast(String(error), 'error', { persistent: true });
    });
  return watching;
}

// The retry each feature has; the others are dealt with outside RedLnx and dismissed.
const RETRY = {
  sidecar: () => invoke('retry_unwritten_sidecars'),
  metadata: () => invoke('retry_unwritten_metadata'),
  runtime: (block) => installEngine(block.scope),
  catalog: () => invoke('repair_library_and_restart'),
};

export const canRetryBlock = (block) => Boolean(RETRY[block.feature]);

export async function retrySecurityBlock(block) {
  try {
    await RETRY[block.feature](block);
  } catch (error) {
    showToast(String(error), 'error', { persistent: true });
  }
}

export async function dismissSecurityBlock(block) {
  try {
    await invoke('dismiss_security_block', { feature: block.feature, kind: block.kind, scope: block.scope ?? null });
  } catch (error) {
    showToast(String(error), 'error');
  }
}
