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
  import { tick, untrack } from 'svelte';
  import A11yPanel from '../molecules/A11yPanel.svelte';
  import AboutIsland from '../molecules/AboutIsland.svelte';
  import EditDialog from '../molecules/EditDialog.svelte';
  import Button from '../atoms/Button.svelte';
  import Input from '../atoms/Input.svelte';
  import { applyA11yDom, applyUiScale } from '../../features/a11y.js';
  import SettingsNavigation from '../molecules/SettingsNavigation.svelte';
  import SidebarSearch from '../molecules/SidebarSearch.svelte';
  import SettingLabel from '../molecules/SettingLabel.svelte';
  import SearchableCombobox from '../molecules/SearchableCombobox.svelte';
  import AppearanceCustomizer from './AppearanceCustomizer.svelte';
  import ThemePicker from '../molecules/ThemePicker.svelte';
  import DisplayCmPreview from '../molecules/DisplayCmPreview.svelte';
  import { SETTINGS_SECTIONS, SETTINGS_ANCHORS } from '../lib/settings-sections.js';
  import Checkbox from '../atoms/Checkbox.svelte';
  import CloseButton from '../atoms/CloseButton.svelte';
  import HoldButton from '../atoms/HoldButton.svelte';
  import Pill from '../atoms/Pill.svelte';
  import ModelTaskIcon from '../atoms/ModelTaskIcon.svelte';
  import ModelCard from '../molecules/ModelCard.svelte';
  import ModelRepairDialog from '../molecules/ModelRepairDialog.svelte';
  import AlertMark from '../atoms/AlertMark.svelte';
  import { compileModelLabel } from '../lib/engine-compile.js';
  import Modal from '../molecules/Modal.svelte';
  import EngineOrderCard from '../molecules/EngineOrderCard.svelte';
  import NativeTitleBarSetting from '../molecules/NativeTitleBarSetting.svelte';
  import AppIconSetting from '../molecules/AppIconSetting.svelte';
  import ExportPerformanceSettings from '../molecules/ExportPerformanceSettings.svelte';
  import BackgroundJobsSettings from './BackgroundJobsSettings.svelte';
  import { onSettingsAnchor } from '../lib/settings-anchor.js';
  import { librarySelection, selectionPhotoCount } from '../lib/library/library-selection.svelte.js';
  import { openGpxGeotag } from '../lib/library/gpx-geotag.svelte.js';
  import RuntimeAccelPanel from './RuntimeAccelPanel.svelte';
  import SystemCheck from '../molecules/SystemCheck.svelte';
  import { runSystemCheck, systemCheck } from '../lib/system-check.svelte.js';
  import { setUpdateChecks, updateCheck } from '../lib/update-check.svelte.js';
  import KeyboardShortcutsSettings from './KeyboardShortcutsSettings.svelte';
  import WatermarkStudio from './WatermarkStudio.svelte';
  import PluginsSettings from './PluginsSettings.svelte';
  import { canStartPrograms, chooseExternalEditor, externalEditorName, externalEditorPath } from '../lib/external-editor.svelte.js';
  import { reorder } from '../lib/motion-transitions.js';
  import { catalogFolder, chooseMoveTarget, loadCatalogStatus, openCatalog } from '../lib/catalog-folder.svelte.js';
  import CatalogPlacementNote from '../molecules/CatalogPlacementNote.svelte';
  import { libraryVolumeAvailability, libraryVolumeSpace } from '../lib/library-bridge.js';
  import {
    getUiMotionEnabled,
    setUiMotionEnabled,
  } from '../motion-preference.js';
  import {
    completeEngineOrder,
    insertionIndexAt,
    reorderByInsertion,
    stepEnginePriority,
  } from '../lib/engine-order.js';
  import { coreStore } from '../lib/store-bridge.js';
  import { jobsStore } from '../lib/jobs-store.svelte.js';
  import {
    invoke,
    listen,
    seedSettings,
    writeSettings,
    writeEnginePriority,
    preferEngine,
    visibleEngineIds,
    defaultEnginePriority,
    normalizeEnginePriority,
    engineStatus,
    formatInstallProgress,
    setFooterStatus,
    openPath,
    getDisplayCm,
    setDisplayCmFlag,
    showToast,
    isWindowsSystem,
    isMacSystem,
    isLinuxSystem,
    engineDisplayName,
    ENGINE_DEFINITIONS,
    themeParts,
    joinTheme,
    DEFAULT_SETTINGS,
    t,
    setLanguage,
    applyTranslations,
    reopenOnboarding,
  } from '../lib/settings-bridge.js';
  import { announceDownload } from '../lib/jobs-store.svelte.js';

  let lang = $state(document.documentElement.lang || 'en');
  $effect(() => {
    const obs = new MutationObserver(() => { lang = document.documentElement.lang || 'en'; });
    obs.observe(document.documentElement, { attributes: true, attributeFilter: ['lang'] });
    return () => obs.disconnect();
  });
  const tr = (key, params) => { void lang; return t(key, params); };

  let settings = $state(null);
  let accelPanel = $state(null);
  let runtimeStatus = $state({});
  let systemInfo = $state({});
  let buildInfo = $state(null);
  let storage = $state(null);
  let busy = $state(true);
  let engineOrderBusy = $state(false);
  let engineOrderError = $state('');
  let draggingEngine = $state(null);
  let insertionIndex = $state(null);
  let engineGrid = $state(null);
  let dragOriginY = $state(0);
  let dragOffsetY = $state(0);
  let displayCm = $state(getDisplayCm());
  let displayCmStatus = $state(null);
  let uiMotion = $state(getUiMotionEnabled());
  let confirmReset = $state(false);
  let resetPhrase = $state('');
  let resetBusy = $state(false);
  let resetError = $state('');
  let cameraAssets = $state(null);
  let cameraAssetsBusy = $state(false);
  let featureModels = $state(null);
  let featureModelsBusy = $state(false);
  let repairOpen = $state(false);
  let catalogBackupBusy = $state(false);
  let volumes = $state([]);
  let volumeSpace = $state({});
  let catalogBackupEstimate = $state(null);
  let catalogBackupDestination = $state('');
  let confirmCatalogBackup = $state(false);
  // A chosen folder can become the catalog's backups folder, the scheduled one's too.
  let rememberCatalogBackupFolder = $state(false);
  let catalogRestoreInspection = $state(null);
  let catalogRestorePath = $state('');
  let catalogRestoreMode = $state('merge');
  let confirmCatalogRestore = $state(false);

  const PREVIEW_LARGE_TARGETS = [1024, 1440, 2048];
  let previewsCfg = $state(null);
  let previewsStats = $state(null);
  let previewsStatsLoading = $state(false);
  let previewsBusy = $state(false);
  let confirmPurge = $state(false);

  // An install started from the system check lands in the panels below too.
  $effect(() => {
    if (Object.values(systemCheck.jobs).includes('done')) untrack(() => void loadAll());
  });

  async function loadAll() {
    busy = true;
    try {
      // The camera profiles count the system's DCP profiles, the slow part:
      // the page does not wait for them.
      invoke('get_camera_profile_assets_status')
        .then((ca) => { cameraAssets = ca || null; })
        .catch((error) => console.error('Settings camera profiles load failed:', error));
      const [s, rs, si, bi, st, fm] = await Promise.all([
        invoke('get_runtime_settings'),
        invoke('get_runtime_status'),
        invoke('get_system_info'),
        invoke('get_build_info'),
        invoke('get_app_storage_info'),
        invoke('get_feature_model_status'),
      ]);
      settings = seedSettings(s);
      runtimeStatus = rs || {};
      systemInfo = si || {};
      buildInfo = bi || null;
      storage = st || null;
      featureModels = fm || null;
    } catch (error) {
      console.error('Settings 2 load failed:', error);
    } finally {
      busy = false;
    }
  }
  $effect(() => {
    let unlisten = null;
    let disposed = false;
    listen('runtime-status-changed', () => void refreshStatus())
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      if (unlisten) unlisten();
    };
  });

  // Read when the page is shown, not at launch. Preview disk sizes walk the
  // whole preview store and load lazily only while the Previews category is open.
  const shown = $derived($coreStore.currentSection === 'settings');
  $effect(() => {
    if (!shown) return;
    untrack(() => {
      if (settings) void refreshStatus();
      else void loadAll();
      void loadPreviewsConfig();
      void loadVolumes();
    });
  });

  $effect(() => {
    if (!shown || category !== 'previews') return;
    untrack(() => {
      if (!previewsCfg) void loadPreviewsConfig();
      // Read at every visit; the last sizes stay on screen meanwhile.
      void loadPreviewsStats();
    });
  });

  loadCatalogStatus().catch(() => {});

  async function loadVolumes() {
    try {
      volumes = (await libraryVolumeAvailability()) ?? [];
    } catch (_) {
      volumes = [];
    }
    void loadVolumeSpace();
  }

  // The root a catalog volume id names, as the catalog's `volume_root` reads it.
  function volumeRoot(volume) {
    if (isWindowsSystem(systemInfo)) return volume.startsWith('\\\\') ? volume : `${volume}\\`;
    return volume.startsWith('/') ? volume : '/';
  }

  // Capacity of the connected volumes only: a drive whose server is down
  // answers late or never.
  async function loadVolumeSpace() {
    const ids = volumes.filter((volume) => volume.online).map((volume) => volume.volume);
    if (!ids.length) return;
    try {
      const rows = await libraryVolumeSpace(ids.map(volumeRoot));
      volumeSpace = Object.fromEntries(rows.map((row, index) => [ids[index], row]));
    } catch (_) {
      volumeSpace = {};
    }
  }

  const VOLUME_KIND_KEYS = {
    network: 'catalog.volumeKindNetwork',
    removable: 'catalog.volumeKindRemovable',
    external: 'catalog.volumeKindExternal',
  };
  function volumeLine(volume) {
    const space = volumeSpace[volume.volume];
    return [
      VOLUME_KIND_KEYS[space?.kind] ? tr(VOLUME_KIND_KEYS[space.kind]) : '',
      space?.label || '',
      tr('settings.volumePhotos', { count: volume.photo_count }),
    ].filter(Boolean).join(', ');
  }

  async function loadPreviewsConfig() {
    try {
      previewsCfg = await invoke('library_previews_config_get');
    } catch (_) {
      void 0;
    }
  }

  async function loadPreviewsStats(force = false) {
    if (previewsStatsLoading && !force) return;
    previewsStatsLoading = true;
    try {
      previewsStats = await invoke('library_previews_stats');
    } catch (_) {
      void 0;
    } finally {
      previewsStatsLoading = false;
    }
  }

  async function savePreviewsCfg(patch) {
    if (!previewsCfg) return;
    const next = { ...previewsCfg, ...patch };
    previewsCfg = await invoke('library_previews_config_set', { config: next });
    if (patch.largeTarget !== undefined) void loadPreviewsStats(true);
  }

  async function purgePreviews() {
    confirmPurge = false;
    previewsBusy = true;
    try {
      await invoke('library_previews_purge', { tier: null });
      window.dispatchEvent(new CustomEvent('redlnx:face-crops-purged'));
      previewsStats = null;
      void loadPreviewsStats(true);
      showToast(t('settings.previewsPurged'), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      previewsBusy = false;
    }
  }

  async function purgeFaceCrops() {
    previewsBusy = true;
    try {
      await invoke('library_previews_purge', { tier: 'faces' });
      window.dispatchEvent(new CustomEvent('redlnx:face-crops-purged'));
      void loadPreviewsStats(true);
      showToast(t('settings.previewsFacesPurged'), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      previewsBusy = false;
    }
  }

  async function rebuildPreviews() {
    previewsBusy = true;
    try {
      await invoke('library_previews_purge', { tier: null });
      await invoke('library_previews_start');
      previewsStats = null;
      void loadPreviewsStats(true);
      showToast(t('settings.previewsRebuilding'), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      previewsBusy = false;
    }
  }

  function formatBytes(bytes) {
    const value = Number(bytes) || 0;
    if (value >= 1024 ** 4) return `${(value / 1024 ** 4).toFixed(2)} TB`;
    if (value >= 1024 ** 3) return `${(value / 1024 ** 3).toFixed(1)} GB`;
    if (value >= 1024 ** 2) return `${(value / 1024 ** 2).toFixed(0)} MB`;
    if (value >= 1024) return `${(value / 1024).toFixed(0)} KB`;
    return `${value} B`;
  }

  function backupRows(value) {
    return (value?.tableCounts || []).reduce((total, table) => total + Number(table.rows || 0), 0);
  }

  // Without a chosen folder the backup goes into the catalog's `backups/`.
  async function prepareCatalogBackup(choose = false) {
    const destination = choose ? await invoke('select_folder') : null;
    if (choose && !destination) return;
    catalogBackupBusy = true;
    try {
      catalogBackupDestination = destination;
      rememberCatalogBackupFolder = false;
      catalogBackupEstimate = await invoke('catalog_backup_estimate', { destination });
      confirmCatalogBackup = true;
    } catch (error) {
      showToast(String(error), 'error', { persistent: true });
    } finally {
      catalogBackupBusy = false;
    }
  }

  async function createCatalogBackup() {
    confirmCatalogBackup = false;
    catalogBackupBusy = true;
    try {
      const report = await invoke('catalog_backup_create', {
        destination: catalogBackupDestination,
        remember: rememberCatalogBackupFolder,
      });
      showToast(tr('settings.catalogBackupCreated', { path: report.bundlePath }), 'success');
      if (rememberCatalogBackupFolder) await loadCatalogStatus();
    } catch (error) {
      showToast(String(error), 'error', { persistent: true });
    } finally {
      catalogBackupBusy = false;
    }
  }

  async function prepareCatalogRestore() {
    const path = await invoke('select_folder');
    if (!path) return;
    catalogBackupBusy = true;
    try {
      catalogRestorePath = path;
      catalogRestoreInspection = await invoke('catalog_backup_inspect', { path });
      confirmCatalogRestore = true;
    } catch (error) {
      showToast(String(error), 'error', { persistent: true });
    } finally {
      catalogBackupBusy = false;
    }
  }

  async function restoreCatalogBackup() {
    confirmCatalogRestore = false;
    catalogBackupBusy = true;
    try {
      const report = await invoke('catalog_backup_restore', {
        path: catalogRestorePath,
        mode: catalogRestoreMode,
      });
      showToast(tr('settings.catalogRestoreCompleted', {
        rows: report.restoredRows,
        conflicts: report.conflicts,
      }), 'success');
    } catch (error) {
      showToast(String(error), 'error', { persistent: true });
    } finally {
      catalogBackupBusy = false;
    }
  }

  async function refreshStatus() {
    try {
      const [rs, si, fm] = await Promise.all([
        invoke('get_runtime_status'), invoke('get_system_info'), invoke('get_feature_model_status'),
      ]);
      runtimeStatus = rs || {};
      systemInfo = si || {};
      featureModels = fm || null;
    } catch (_) { void 0; }
  }

  async function downloadCameraLooks() {
    cameraAssetsBusy = true;
    try {
      cameraAssets = await invoke('download_camera_looks');
      showToast(t('settings.cameraLooksInstalled'), 'success');
    } catch (error) {
      showToast(String(error), 'error', { persistent: true });
    } finally {
      cameraAssetsBusy = false;
    }
  }

  async function downloadFeatureModels(modelIds = null) {
    featureModelsBusy = true;
    announceDownload('settings.featureModels');
    let unlisten = null;
    try {
      unlisten = await listen('runtime-install-progress', (event) => {
        const next = formatInstallProgress(event.payload);
        setFooterStatus(
          next.text ? `${t('settings.featureModels')} - ${next.text}` : t('settings.featureModels'),
          'working',
          { progress: next.pct, indeterminate: next.indeterminate },
        );
      }).catch(() => null);
      featureModels = await invoke('download_feature_models', { modelIds });
      showToast(t(featureModels.reloadRecommended?.length
        ? 'settings.featureModelsReloadRecommended'
        : 'settings.featureModelsInstalled'), 'success');
      setFooterStatus(t('settings.installed'), 'success', { autoResetMs: 4000 });
    } catch (error) {
      showToast(String(error), 'error', { persistent: true });
      setFooterStatus(t('settings.runtimeSetupFailed'), 'error', { autoResetMs: 4000 });
    } finally {
      if (unlisten) unlisten();
      announceDownload(null);
      featureModelsBusy = false;
    }
  }

  async function downloadSearchModel() {
    featureModelsBusy = true;
    announceDownload('settings.searchModel');
    let unlisten = null;
    try {
      unlisten = await listen('runtime-install-progress', (event) => {
        const next = formatInstallProgress(event.payload);
        setFooterStatus(
          next.text ? `${t('settings.searchModel')} - ${next.text}` : t('settings.searchModel'),
          'working',
          { progress: next.pct, indeterminate: next.indeterminate },
        );
      }).catch(() => null);
      await invoke('download_search_model');
      featureModels = await invoke('get_feature_model_status');
      showToast(t('settings.featureModelsInstalled'), 'success');
      setFooterStatus(t('settings.installed'), 'success', { autoResetMs: 4000 });
    } catch (error) {
      showToast(String(error), 'error', { persistent: true });
      setFooterStatus(t('settings.runtimeSetupFailed'), 'error', { autoResetMs: 4000 });
    } finally {
      if (unlisten) unlisten();
      announceDownload(null);
      featureModelsBusy = false;
    }
  }

  let removeTarget = $state(null);

  async function confirmRemoveModel() {
    const target = removeTarget;
    if (!target || featureModelsBusy) return;
    featureModelsBusy = true;
    try {
      const result = await invoke('remove_feature_model', { modelId: target.id });
      if (result?.status) featureModels = result.status;
      const freed = result?.freedBytes ?? target.bytes ?? 0;
      showToast(
        t('settings.featureModelRemoved', { name: target.name, size: formatBytes(freed) }),
        'success',
      );
      removeTarget = null;
    } catch (error) {
      showToast(String(error), 'error', { persistent: true });
    } finally {
      featureModelsBusy = false;
    }
  }

  function searchModelLabel(id) {
    return id === 'search-gemma'
      ? tr('settings.searchModelGemma')
      : tr('settings.searchModelSiglip');
  }

  function featureModelLabel(id) {
    const keys = {
      'depth-anything-v2-small': 'featureModelDepth',
      'zim-vitb': 'featureModelClick',
      'birefnet-general': 'featureModelSubject',
      'birefnet-matting': 'featureModelHair',
      'vitmatte-small': 'featureModelHair',
      'birefnet-hr-matting': 'featureModelSubjectEdge',
      'upernet-sky': 'featureModelSky',
      'vitmatte-base': 'featureModelSkyEdge',
      'face-parts-resnet18': 'featureModelFaceParts',
      'arcface-r50': 'featureModelFaceRecognition',
      'birefnet-lite': 'featureModelSubjectLite',
      'birefnet-lite-512': 'featureModelSubjectLite',
      'birefnet-dynamic-512': 'featureModelSubjectDynamic',
      rvm: 'featureModelPeopleRvm',
      modnet: 'featureModelPeopleModnet',
      'efficient-sam': 'featureModelClickLight',
      geocalib: 'checkFamilyUpright',
    };
    return tr(`settings.${keys[id]}`);
  }

  function repairLabel(id) {
    if (id === 'search') return tr('settings.searchModel');
    if (id === 'camera-looks') return tr('settings.repair.cameraLooks');
    if (id === 'tensorrt-rtx') return 'TensorRT-RTX';
    if (ENGINE_DEFINITIONS[id]) return engineDisplayName(id, systemInfo);
    return featureModelLabel(id);
  }

  const shownModels = $derived(
    (featureModels?.models ?? []).filter(
      (model) => model.offered || model.ready || model.removable,
    ),
  );
  const shownSearchModels = $derived(
    (featureModels?.searchModels ?? []).filter(
      (model) => model.active || model.ready || model.removable,
    ),
  );
  const shownReady = $derived(shownModels.filter((model) => model.ready).length);

  // The job each downloadable model does: its icon and its tip.
  const MODEL_TASKS = {
    geocalib: 'upright',
    'depth-anything-v2-small': 'depth',
    'zim-vitb': 'click',
    'efficient-sam': 'click',
    'birefnet-general': 'subject',
    'birefnet-lite': 'subject',
    'birefnet-lite-512': 'subject',
    'birefnet-dynamic-512': 'subject',
    'birefnet-matting': 'hair',
    'vitmatte-small': 'hair',
    'birefnet-hr-matting': 'edge',
    'upernet-sky': 'sky',
    'face-parts-resnet18': 'face',
    rvm: 'people',
    modnet: 'people',
    'arcface-r50': 'people',
  };
  const modelTask = (id) => MODEL_TASKS[id] ?? 'subject';
  // On disk or not is the card's footer; this line only says what the model is
  // doing now and the engine its last session ran on.
  function modelCardState(model) {
    if (model.error) return tr('settings.featureModelError');
    if (model.compiling) return tr('settings.featureModelCompiling');
    const state = model.loading
      ? tr('settings.featureModelLoading')
      : model.inUse
        ? tr('engine.inUse')
        : model.loaded
          ? tr('settings.featureModelLoaded')
          : '';
    return [state, ...(model.providers || [])].filter(Boolean).join(', ');
  }

  // A model's "Compiling" follows the compilation while the page is open.
  let compileShown = '';
  $effect(() => {
    const graph = jobsStore.engineCompile?.model || '';
    if (graph === compileShown) return;
    compileShown = graph;
    untrack(() => {
      if (!shown || !featureModels) return;
      invoke('get_feature_model_status')
        .then((fm) => { if (fm) featureModels = fm; })
        .catch(() => {});
    });
  });
  const modelCardLabels = $derived.by(() => {
    void lang;
    return {
      installed: tr('settings.featureModelsInstalled'),
      verify: tr('settings.featureModelVerify'),
      remove: tr('settings.featureModelRemove'),
      download: tr('settings.download'),
    };
  });


  async function importSystemProfiles() {
    cameraAssetsBusy = true;
    try {
      cameraAssets = await invoke('import_system_camera_profiles');
      showToast(t('settings.cameraProfilesImported', { count: cameraAssets.importedDcpCount }), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      cameraAssetsBusy = false;
    }
  }

  async function importProfilesFromFolder() {
    const picked = await invoke('select_photo_sources', { directory: true });
    const folder = Array.isArray(picked) ? picked[0] : picked;
    if (!folder) return;
    cameraAssetsBusy = true;
    try {
      cameraAssets = await invoke('import_camera_profiles_from_folder', { folder });
      showToast(t('settings.cameraProfilesImported', { count: cameraAssets.importedDcpCount }), 'success');
    } catch (error) {
      showToast(String(error), 'error');
    } finally {
      cameraAssetsBusy = false;
    }
  }

  const setupEngines = $derived.by(() => {
    const ids = new Set();
    if (isWindowsSystem(systemInfo) || isLinuxSystem(systemInfo)) ids.add('vulkan');
    if (isWindowsSystem(systemInfo)) {
      ids.add('cuda');
      ids.add('directml');
    }
    return ids;
  });

  // DirectML download hint for a non-NVIDIA GPU without that flavour
  // installed; dismissed for good via one stored flag.
  const RUNTIME_HINT_DISMISS_KEY = 'redlnx.settings.directmlHintDismissed';
  let runtimeHintDismissed = $state(localStorage.getItem(RUNTIME_HINT_DISMISS_KEY) === '1');
  const recommendedInstall = $derived(runtimeStatus.recommendedInstall || null);
  const showRuntimeHint = $derived(!runtimeHintDismissed && Boolean(recommendedInstall));
  function dismissRuntimeHint() {
    runtimeHintDismissed = true;
    try { localStorage.setItem(RUNTIME_HINT_DISMISS_KEY, '1'); } catch (_) { void 0; }
  }

  // macOS: the sensor denoise and the other models lead with different
  // engines, so each chain is shown as the backend resolves it.
  const macEngineName = (engine) => tr(`engine.${engine.replace(/-(\w)/g, (_, c) => c.toUpperCase())}MacName`);
  const engineChains = $derived.by(() => {
    if (!isMacSystem(systemInfo)) return [];
    return [
      { label: tr('settings.checkFamilyDenoise'), engines: runtimeStatus.denoiseChain },
      { label: tr('settings.engineChainModels'), engines: runtimeStatus.modelsChain },
    ].filter((chain) => Array.isArray(chain.engines));
  });

  const engineCards = $derived.by(() => {
    if (!settings) return [];
    const visible = visibleEngineIds(systemInfo, runtimeStatus);
    const ordered = completeEngineOrder(normalizeEnginePriority(settings.enginePriority, systemInfo), visible);
    const preferred = ordered.filter((e) => e !== 'cpu')[0] || null;
    // TensorRT-RTX has no place in the order: it runs some models on CUDA's
    // card, which shows its state wherever the status lists it.
    const tensorRt = runtimeStatus.engines?.some((entry) => entry.engine === 'tensorrt-rtx')
      ? { name: 'TensorRT-RTX', status: engineStatus('tensorrt-rtx', runtimeStatus) }
      : null;
    // The models whose session runs on an engine, its plugin's with CUDA's.
    const runsOn = (id, name) => (runtimeStatus.engines?.find((entry) => entry.engine === id)?.observedConsumers || [])
      .map((consumer) => ({ consumer: compileModelLabel(consumer), provider: name }));
    const once = (rows) => rows.filter((row, index) =>
      rows.findIndex((other) => other.consumer === row.consumer && other.provider === row.provider) === index);
    return ordered.map((engine) => ({
      engine,
      isCpu: engine === 'cpu',
      canSetup: setupEngines.has(engine),
      provider: engineDisplayName(engine, systemInfo),
      plugin: engine === 'cuda' ? tensorRt : null,
      runs: once([
        ...runsOn(engine, engineDisplayName(engine, systemInfo)),
        ...(engine === 'cuda' && tensorRt ? runsOn('tensorrt-rtx', tensorRt.name) : []),
      ]).sort((a, b) => a.consumer.localeCompare(b.consumer)),
      status: engineStatus(engine, runtimeStatus),
      isPreferred: engine === preferred,
    }));
  });

  const subjectModelEffective = $derived.by(() => {
    if (!featureModels) return tr('common.unavailable');
    const general = featureModels.models?.find((m) => m.id === 'birefnet-general');
    if (general?.ready) return tr('settings.subjectModelGeneral');
    if (featureModels.birefnetFallbackReady) return tr('settings.subjectModelLite');
    const ready = (id) => featureModels.models?.find((m) => m.id === id)?.ready;
    if (ready('birefnet-dynamic-512')) return tr('settings.featureModelSubjectDynamic');
    // Without a BiRefNet the Subject is people matting, and says so.
    if (ready('rvm')) return tr('settings.checkPeopleOnly', { model: 'RVM' });
    if (ready('modnet')) return tr('settings.checkPeopleOnly', { model: 'MODNet' });
    return tr('settings.subjectModelMissing');
  });

  async function applyPatch(patch) {
    if (!settings) return;
    settings = await writeSettings(patch);
    if ('embeddingModel' in patch || 'faceModel' in patch || 'subjectModel' in patch) {
      invoke('get_feature_model_status')
        .then((fm) => { if (fm) featureModels = fm; })
        .catch(() => {});
    }
  }
  // The address the download client takes: http(s), the scheme optional.
  let proxyError = $state('');
  function saveProxyUrl(value) {
    const url = value.trim();
    let valid = !url;
    try {
      const parsed = new URL(url.includes('://') ? url : `http://${url}`);
      valid ||= ['http:', 'https:'].includes(parsed.protocol) && Boolean(parsed.hostname);
    } catch (_) {
      void 0;
    }
    proxyError = valid ? '' : tr('settings.proxyInvalid');
    // Clearing the address drops the login with it.
    if (valid) applyPatch(url ? { proxyUrl: url } : { proxyUrl: '', proxyUsername: '', proxyPassword: '' });
  }
  async function saveEngineOrder(next) {
    if (!settings || engineOrderBusy) return;
    const current = engineCards.map((card) => card.engine);
    if (current.join(',') === next.join(',')) return;
    const previous = settings;
    settings = { ...settings, device: 'custom', enginePriority: next };
    engineOrderBusy = true;
    engineOrderError = '';
    try {
      settings = await writeEnginePriority(next);
      await refreshStatus();
      showToast(t('settings.engineOrderSaved'), 'success');
      accelPanel?.offerRestart();
    } catch (error) {
      settings = previous;
      engineOrderError = t('settings.engineOrderSaveFailed', { error: String(error) });
      showToast(engineOrderError, 'error');
    } finally {
      engineOrderBusy = false;
    }
  }

  // Auto runs the app's own order; the core is chosen at the next start.
  async function setProviderMode(mode) {
    if (!settings || engineOrderBusy) return;
    const current = engineCards.map((card) => card.engine);
    engineOrderBusy = true;
    engineOrderError = '';
    try {
      settings = mode === 'auto'
        ? await writeSettings({ device: 'auto', enginePriority: defaultEnginePriority(systemInfo) })
        : await writeEnginePriority(current);
      await refreshStatus();
      accelPanel?.offerRestart();
    } catch (error) {
      engineOrderError = t('settings.engineOrderSaveFailed', { error: String(error) });
      showToast(engineOrderError, 'error');
    } finally {
      engineOrderBusy = false;
    }
  }


  function prefer(engine) {
    const current = engineCards.map((card) => card.engine);
    void saveEngineOrder(preferEngine(current, engine, systemInfo));
  }

  function beginEngineDrag(engine, clientY) {
    if (engineOrderBusy || engine === 'cpu') return;
    draggingEngine = engine;
    insertionIndex = null;
    dragOriginY = clientY;
    dragOffsetY = 0;
  }

  function acceleratedMidpoints() {
    if (!engineGrid) return [];
    return [...engineGrid.querySelectorAll('.engine-slot')]
      .filter((slot) => slot.dataset.engine !== 'cpu')
      .map((slot) => {
        const box = slot.getBoundingClientRect();
        return box.top + box.height / 2;
      });
  }

  function trackEngineDrag(clientY) {
    if (!draggingEngine) return;
    dragOffsetY = clientY - dragOriginY;
    insertionIndex = insertionIndexAt(clientY, acceleratedMidpoints());
  }

  function endEngineDrag() {
    draggingEngine = null;
    insertionIndex = null;
    dragOffsetY = 0;
  }

  function commitEngineDrag() {
    const engine = draggingEngine;
    const index = insertionIndex;
    const current = engineCards.map((card) => card.engine);
    endEngineDrag();
    if (!engine) return;
    void saveEngineOrder(reorderByInsertion(current, engine, index, visibleEngineIds(systemInfo)));
  }

  const insertionEdge = $derived.by(() => {
    if (!draggingEngine || insertionIndex === null) return null;
    const current = engineCards.map((card) => card.engine);
    const next = reorderByInsertion(current, draggingEngine, insertionIndex, visibleEngineIds(systemInfo));
    if (next.join(',') === current.join(',')) return null;
    const accelerated = current.filter((engine) => engine !== 'cpu').length;
    return insertionIndex >= accelerated
      ? { slot: accelerated - 1, side: 'after' }
      : { slot: insertionIndex, side: 'before' };
  });

  function moveEngineWithKeyboard(engine, delta) {
    const current = engineCards.map((card) => card.engine);
    void saveEngineOrder(stepEnginePriority(current, engine, delta, visibleEngineIds(systemInfo)));
  }

  function toggleDisplayCm(on) {
    displayCm = on;
    setDisplayCmFlag(on);
    if (on) void refreshDisplayCmStatus();
  }

  // The monitor may have no readable or a LUT-based profile; show the
  // effective state the backend reports.
  async function refreshDisplayCmStatus() {
    try {
      displayCmStatus = await invoke('display_cm_status');
    } catch {
      displayCmStatus = null;
    }
  }

  $effect(() => {
    if (displayCm) void refreshDisplayCmStatus();
    else displayCmStatus = null;
  });

  function toggleUiMotion(on) {
    uiMotion = setUiMotionEnabled(on);
  }

  async function resetDefaults() {
    if (!confirmReset || resetBusy || resetPhrase.trim() !== tr('settings.resetWord')) return;
    resetBusy = true;
    resetError = '';
    const previousOrder = (settings?.enginePriority || []).join(',');
    try {
      settings = await writeSettings({ ...DEFAULT_SETTINGS, enginePriority: [...DEFAULT_SETTINGS.enginePriority] });
      uiMotion = setUiMotionEnabled(true);
      applyA11yDom({ contrastHigh: settings.a11yContrastHigh, colorblind: settings.a11yColorblind });
      await applyUiScale(settings.a11yUiScale);
      setLanguage(settings.language);
      applyTranslations();
      confirmReset = false;
      resetPhrase = '';
      showToast(t('settings.settingsSaved'), 'success');
      if ((settings?.enginePriority || []).join(',') !== previousOrder) accelPanel?.offerRestart();
    } catch (error) {
      resetError = String(error);
    } finally {
      resetBusy = false;
    }
  }

  async function changeLanguage(value) {
    await applyPatch({ language: value });
    setLanguage(value);
    applyTranslations();
    lang = document.documentElement.lang || value;
  }

  const numberPatch = (key, value, min, max) => {
    const n = Number.parseInt(value, 10);
    if (Number.isFinite(n)) applyPatch({ [key]: Math.max(min, Math.min(max, n)) });
  };

  const providerUses = $derived(
    Array.isArray(runtimeStatus.providerRegistry) ? runtimeStatus.providerRegistry : [],
  );
  // The registry by the feature the user knows: two sessions of one feature
  // (Search's text and image encoders) are one row per engine.
  const featureUses = $derived.by(() => {
    void lang;
    const rows = new Map();
    for (const row of providerUses) {
      const feature = compileModelLabel(row.consumer);
      rows.set(`${feature}|${row.provider}`, { feature, provider: row.provider });
    }
    return [...rows.values()].sort((a, b) => a.feature.localeCompare(b.feature));
  });
  // Majority provider plus a count of the rest; a tie goes to the earlier
  // provider in the chain (TensorRT-RTX before CUDA).
  const providerCounts = $derived.by(() => {
    const counts = new Map();
    for (const row of providerUses) counts.set(row.provider, (counts.get(row.provider) || 0) + 1);
    const chain = Array.isArray(runtimeStatus.sessionFallbackChain) ? runtimeStatus.sessionFallbackChain : [];
    const rank = (provider) => (chain.includes(provider) ? chain.indexOf(provider) : chain.length);
    return [...counts.entries()].sort((a, b) => b[1] - a[1] || rank(a[0]) - rank(b[0]));
  });
  const activeProvider = $derived.by(() => {
    void lang;
    return providerCounts.length ? providerCounts[0][0] : t('engine.noModelRunYet');
  });
  const providerOthers = $derived.by(() => {
    void lang;
    return providerCounts
      .slice(1)
      .map(([provider, count]) => t('settings.providerOthers', { count, total: providerUses.length, provider }));
  });
  const configuredOrder = $derived(Array.isArray(runtimeStatus.configuredOrder) ? runtimeStatus.configuredOrder : []);
  const sessionChain = $derived(Array.isArray(runtimeStatus.sessionFallbackChain) ? runtimeStatus.sessionFallbackChain : []);
  const THEMES = [
    ['carbon', 'settings.themeCarbon'],
    ['darkroom', 'settings.themeDarkroom'],
    ['ember', 'settings.themeEmber'],
    ['sage', 'settings.themeSage'],
    ['neotokyo', 'settings.themeNeoTokyo'],
    ['cyberlemon', 'settings.themeCyberLemon'],
    ['rosepine', 'settings.themeRosepine'],
    ['gruvbox', 'settings.themeGruvbox'],
    ['mono', 'settings.themeMono'],
    ['boringgrey', 'settings.themeBoringGrey'],
    ['custom', 'settings.themeCustom'],
  ];
  const SCHEMES = [
    ['dark', 'settings.schemeDark'],
    ['light', 'settings.schemeLight'],
  ];
  const theme = $derived(themeParts(settings?.theme));

  const LANGS = [
    ['en', 'settings.langEnglish'],
    ['it', 'settings.langItalian'],
    ['fr', 'settings.langFrench'],
    ['de', 'settings.langGerman'],
    ['zh-CN', 'settings.langChinese'],
    ['pt-BR', 'settings.langPortuguese'],
    ['es', 'settings.langSpanish'],
    ['ja', 'settings.langJapanese'],
    ['ko', 'settings.langKorean'],
    ['nl', 'settings.langDutch'],
    ['pl', 'settings.langPolish'],
    ['ru', 'settings.langRussian'],
    ['zh-TW', 'settings.langTraditionalChinese'],
    ['sv', 'settings.langSwedish'],
    ['nb', 'settings.langNorwegianBokmal'],
    ['th', 'settings.langThai'],
    ['tr', 'settings.langTurkish'],
    ['id', 'settings.langIndonesian'],
    ['vi', 'settings.langVietnamese'],
    ['uk', 'settings.langUkrainian'],
    ['hi', 'settings.langHindi'],
    ['ar', 'settings.langArabic'],
  ];
  const COLLATERAL_PLACEMENT = [
    ['beside-photos', 'settings.collateralPlacementBeside'],
    ['app-only', 'settings.collateralPlacementAppOnly'],
  ];
  const storageRows = $derived.by(() => {
    if (!storage) return [];
    return [
      ['settings.modelsDir', storage.models_dir],
      ['settings.appDataDir', storage.app_data_dir],
      ['settings.logDir', storage.logs_dir],
      ['settings.styleLibraryFile', storage.style_library_path],
    ];
  });

  let category = $state('system');
  let installedEditors = $state([]);
  $effect(() => {
    if (!shown || category !== 'storage') return;
    let active = true;
    invoke('installed_external_editors')
      .then((paths) => { if (active) installedEditors = paths || []; })
      .catch((error) => { if (active) showToast(String(error), 'error'); });
    return () => { active = false; };
  });
  let query = $state('');
  let visited = $state([]);
  let heading = $state(null);
  const categories = $derived.by(() => {
    void lang;
    return SETTINGS_SECTIONS.map((entry) => ({
      ...entry,
      title: tr(entry.title),
      description: tr(entry.description),
      search: [tr(entry.title), tr(entry.description), ...entry.terms.map((key) => tr(key))].join(' ').toLocaleLowerCase(),
    }));
  });
  const navigation = $derived(categories);
  const filteredCategories = $derived(categories.filter((entry) => query.trim().toLocaleLowerCase().split(/\s+/).every((word) => entry.search.includes(word))));

  async function selectCategory(id, focusHeading = true) {
    category = id;
    query = '';
    if (!visited.includes(id)) visited = [...visited, id];
    endEngineDrag();
    await tick();
    if (focusHeading) {
      // Scroll to the top: scrolling the search box into view misaligned
      // categories by the page padding.
      heading?.closest('.main-content')?.scrollTo({ top: 0 });
      document.querySelector(`[data-settings-category="${id}"]`)?.focus({ preventScroll: true });
    }
  }

  $effect(() => {
    if (!settings) return;
    return onSettingsAnchor((anchor) => selectCategory(SETTINGS_ANCHORS[anchor] || anchor, false));
  });
</script>

<main class="page settings-svelte">
  {#if busy && !settings}
    <p class="muted">{tr('common.loading')}</p>
  {:else}
    <div class="settings-layout">
      <aside class="settings-sidebar">
        <p class="sidebar-title">{tr('nav.settings')}</p>
        <SettingsNavigation items={navigation} active={category} onselect={selectCategory} label={tr('settings.navCategories')} />
      </aside>
      <div class="settings-content">
        <div class="settings-search" bind:this={heading}>
          <SidebarSearch bind:value={query} placeholder={tr('settings.navSearch')} />
        </div>
        {#if query.trim()}
          <SettingsNavigation items={filteredCategories} variant="overview" onselect={selectCategory} label={tr('settings.navCategories')} />
          {#if filteredCategories.length === 0}<p class="muted" role="status">{tr('settings.navNoResults')}</p>{/if}
        {/if}
        <section class="settings-category" data-settings-category="system" data-settings-anchor="system" tabindex="-1" hidden={category !== 'system' || !!query.trim()} aria-label={tr('settings.systemBuild')}>
          <article class="surface-panel">
            <p class="panel-title">{tr('settings.systemBuild')}</p>
            <div class="setting-row"><div><b>OS</b></div><strong>{systemInfo.os || '—'}</strong></div>
            <div class="setting-row">
              <div><b>GPU</b></div>
              <strong>{systemInfo.gpu_info || tr('common.unavailable')}</strong>
            </div>
            <div class="setting-row">
              <div><b>{tr('settings.activeProvider')}</b></div>
              <div class="provider-summary">
                <strong>{activeProvider}</strong>
                {#each providerOthers as other (other)}<small>{other}</small>{/each}
              </div>
            </div>
            {#if buildInfo}
              <div class="setting-row"><div><b>{tr('common.version')}</b></div><strong>{buildInfo.versionLabel || `v${buildInfo.version || '0.0.0'}`}</strong></div>
              {#if buildInfo.gitBranch}<div class="setting-row"><div><b>branch</b></div><span class="path-text">{buildInfo.gitBranch}</span></div>{/if}
              {#if buildInfo.gitSha}<div class="setting-row"><div><b>sha</b></div><span class="path-text">{buildInfo.gitSha}</span></div>{/if}
            {/if}
          </article>
          <div class="system-side">
            <article class="surface-panel settings-about">
              <AboutIsland label={tr} version={buildInfo?.versionLabel || ''} />
            </article>
            <article class="surface-panel troubleshoot" data-settings-anchor="troubleshoot" tabindex="-1">
              <p class="panel-title">{tr('settings.troubleshoot')}</p>
              <div class="trouble-head">
                <span class="trouble-mark"><AlertMark tone="danger" size={32} /></span>
                <b>{tr('settings.anyProblem')}</b>
              </div>
              <Button variant="primary" size="sm" block disabled={systemCheck.phase === 'checking'} onclick={runSystemCheck}>{tr('settings.checkRun')}</Button>
              <Button size="sm" block disabled={featureModelsBusy} onclick={() => (repairOpen = true)}>{tr('settings.repair.title')}</Button>
            </article>
          </div>
          {#if systemCheck.phase !== 'idle'}
            <article class="surface-panel check-results">
              <p class="panel-title">{tr('settings.checkTitle')}</p>
              <SystemCheck {tr} onmodels={() => selectCategory('models')} />
            </article>
          {/if}
        </section>
        <section class="settings-category" data-settings-category="appearance" data-settings-anchor="appearance" tabindex="-1" hidden={category !== 'appearance' || !!query.trim()} aria-label={tr('settings.navAppearance')}>
          <article class="surface-panel">
            <p class="panel-title">{tr('settings.interfaceLocalization')}</p>
            <div class="setting-row">
              <div class="label-with-badge">
                <b>{tr('settings.language')}</b>
                <Pill variant="active">{tr('settings.languageCount', { count: LANGS.length })}</Pill>
              </div>
              <div class="language-picker">
                <SearchableCombobox
                  id="settings-language-options"
                  options={LANGS.map(([value, key]) => ({ value, label: tr(key) }))}
                  value={settings.language}
                  preserveOrder
                  placeholder={tr('settings.language')}
                  searchPlaceholder={tr('settings.languageCount', { count: LANGS.length })}
                  emptyLabel={tr('settings.navNoResults')}
                  onchange={(value) => value && changeLanguage(value)}
                />
              </div>
            </div>
            <div class="setting-stack">
              <SettingLabel label={tr('settings.skin')} />
              <ThemePicker
                {tr}
                themes={THEMES}
                schemes={SCHEMES}
                themeId={theme.id}
                scheme={theme.scheme}
                onselect={(id, scheme) => applyPatch({ theme: joinTheme(id, scheme) })}
              />
            </div>
            <div class="embedded-settings">
              <AppearanceCustomizer {tr} themeId={theme.id} scheme={theme.scheme} />
            </div>
            <div class="setting-row">
              <SettingLabel label={tr('settings.uiMotion')} />
              <Checkbox checked={uiMotion} onchange={(e) => toggleUiMotion(e.currentTarget.checked)} />
            </div>
            <div class="embedded-settings">
              <AppIconSetting value={settings.appIcon} onchange={(appIcon) => applyPatch({ appIcon })} label={tr} />
              <NativeTitleBarSetting {systemInfo} label={tr} />
            </div>

            <div class="accessibility-settings">
              <A11yPanel open={category === 'appearance'} variant="inline" />
            </div>
          </article>
        </section>
        <section class="settings-category" data-settings-category="ai" data-settings-anchor="ai" tabindex="-1" hidden={category !== 'ai' || !!query.trim()} aria-label={tr('settings.navGpuEngines')}>
          <article class="surface-panel">
            <p class="panel-title">{tr('settings.navGpuEngines')}</p>
            {#if !isMacSystem(systemInfo)}
            <div class="setting-row">
              <SettingLabel label={tr('settings.providerMode')} />
              <select class="kit-select setting-select" value={settings.device === 'auto' ? 'auto' : 'custom'} disabled={engineOrderBusy} onchange={(e) => setProviderMode(e.currentTarget.value)}>
                <option value="auto">{tr('settings.providerAuto')}</option>
                <option value="custom">{tr('settings.providerCustom')}</option>
              </select>
            </div>
            {/if}
            {#each engineChains as chain (chain.label)}
              <div class="setting-row">
                <SettingLabel label={chain.label} />
                <strong>{#each chain.engines as engine, index (engine)}{#if index}<svg class="provider-arrow" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8h10M9 4l4 4-4 4" /></svg>{/if}{macEngineName(engine)}{/each}</strong>
              </div>
            {/each}
            {#if settings.device !== 'auto' && !isMacSystem(systemInfo)}
            <div class="engine-intro"><SettingLabel label={tr('settings.navEngineOrder')} /></div>
            <div class="engine-grid" role="list" aria-label={tr('settings.engineOrderList')} bind:this={engineGrid}>
              {#each engineCards as card, index (card.engine)}
                <div
                  class="engine-slot"
                  data-engine={card.engine}
                  animate:reorder
                  class:insert-before={insertionEdge?.slot === index && insertionEdge?.side === 'before'}
                  class:insert-after={insertionEdge?.slot === index && insertionEdge?.side === 'after'}
                >
                <EngineOrderCard
                  {card}
                  position={index + 1}
                  busy={engineOrderBusy}
                  dragging={draggingEngine === card.engine}
                  offsetY={draggingEngine === card.engine ? dragOffsetY : 0}
                  label={tr}
                  onsetup={() => accelPanel?.openSetup(card.engine)}
                  onprefer={() => prefer(card.engine)}
                  onmove={(delta) => moveEngineWithKeyboard(card.engine, delta)}
                  ongrab={(clientY) => beginEngineDrag(card.engine, clientY)}
                  ondragmove={trackEngineDrag}
                  oncommit={commitEngineDrag}
                  oncancel={endEngineDrag}
                />
                </div>
              {/each}
            </div>
            {#if engineOrderBusy}
              <p class="engine-order-state" aria-live="polite">{tr('settings.engineOrderSaving')}</p>
            {:else if engineOrderError}
              <p class="engine-order-state error" role="alert">{engineOrderError}</p>
            {/if}
            {/if}
            {#if showRuntimeHint}
              <div class="dml-hint" role="note">
                <span>{recommendedInstall === 'directml' ? tr('settings.directmlHint') : tr('settings.runtimeHint', { engine: engineDisplayName(recommendedInstall, systemInfo) })}</span>
                <button type="button" class="dml-hint-action" onclick={() => accelPanel?.openSetup(recommendedInstall)}>{tr('settings.download')}</button>
                <CloseButton label={tr('common.close')} onclick={dismissRuntimeHint} />
              </div>
            {/if}
            <RuntimeAccelPanel bind:this={accelPanel} {systemInfo} {runtimeStatus} onChanged={loadAll} />
          </article>
          <article class="surface-panel system-summary">
            <p class="panel-title">{tr('settings.systemSummary')}</p>
            <div class="setting-row">
              <b>{tr('settings.activeProvider')}</b>
              <strong>{activeProvider}</strong>
            </div>
                  <dl class="runtime-table">
                    {#each featureUses as row (row.feature + row.provider)}
                      <dt>{row.feature}</dt><dd>{row.provider}</dd>
                    {/each}
                    <dt class="chain">{tr('settings.configuredOrder')}</dt>
                    <dd class="chain">{#each configuredOrder as engine, index (index)}{#if index}<svg class="provider-arrow" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8h10M9 4l4 4-4 4" /></svg>{/if}{engine}{/each}</dd>
                    <dt>{tr('settings.sessionChain')}</dt>
                    <dd>{#each sessionChain as provider, index (index)}{#if index}<svg class="provider-arrow" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8h10M9 4l4 4-4 4" /></svg>{/if}{provider}{/each}</dd>
                  </dl>
          </article>
        </section>
        <section class="settings-category" data-settings-category="models" data-settings-anchor="models" tabindex="-1" hidden={category !== 'models' || !!query.trim()} aria-label={tr('settings.navAiModels')}>
          <article class="surface-panel">
            <div class="models-head">
              <div class="label-with-badge">
                <p class="panel-title">{tr('settings.navAiModels')}</p>
                {#if featureModels && featureModels.installedCount < featureModels.totalCount}
                  <Pill variant="active">
                    {tr('settings.featureModelsNew', { count: featureModels.totalCount - featureModels.installedCount })}
                  </Pill>
                {/if}
              </div>
              <div class="models-actions">
                <Button size="sm" disabled={featureModelsBusy} onclick={() => (repairOpen = true)}>
                  {tr('settings.repair.action')}
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  disabled={featureModelsBusy || featureModels?.installedCount === featureModels?.totalCount}
                  onclick={() => downloadFeatureModels()}
                >
                  {featureModelsBusy
                    ? tr('settings.featureModelsDownloading')
                    : featureModels?.installedCount === featureModels?.totalCount
                      ? tr('settings.featureModelsInstalled')
                      : tr('settings.featureModelsDownloadAll')}
                </Button>
              </div>
            </div>
            {#if !featureModels}<p class="models-note">{tr('common.unavailable')}</p>{/if}
            {#if shownModels.length}
              <!-- How many models the app carries, at a glance: a count and a
                   meter, then one grid for every model and the choices among them. -->
              <div class="model-tally">
                <strong>{shownReady}<span>/{shownModels.length}</span></strong>
                <small>{tr('plugins.installed')}</small>
                <progress value={shownReady} max={shownModels.length} aria-label={tr('settings.featureModels')}></progress>
              </div>
            {/if}
            {#if featureModels?.birefnetFallbackReady}<p class="models-note">{tr('settings.featureModelsLiteFallback')}</p>{/if}
            <div class="model-grid">
              <div class="model-choice">
                <span class="model-choice-head"><ModelTaskIcon task="denoise" /><b>{tr('settings.aiDenoiseModel')}</b></span>
                <select class="kit-select" value={settings.aiDenoiseModel} onchange={(e) => applyPatch({ aiDenoiseModel: e.currentTarget.value })}>
                  <option value="tree_net">{tr('settings.aiDenoiseTreeNet')}</option>
                  <option value="ansel">{tr('settings.aiDenoiseAnsel')}</option>
                  <option value="raw_nind">{tr('settings.aiDenoiseRawNind')}</option>
                </select>
              </div>
              <div class="model-choice" data-settings-anchor="masks" tabindex="-1">
                <span class="model-choice-head">
                  <ModelTaskIcon task="subject" /><b>{tr('settings.subjectModel')}</b>
                </span>
                <select class="kit-select" value={settings.subjectModel} onchange={(e) => applyPatch({ subjectModel: e.currentTarget.value })}>
                  <option value="auto">{tr('settings.subjectModelAuto')}</option>
                  <option value="general">{tr('settings.subjectModelGeneral')}</option>
                  <option value="lite">{tr('settings.subjectModelLite')}</option>
                </select>
                <small>{tr('settings.navEffective', { model: subjectModelEffective })}</small>
              </div>
              <div class="model-choice">
                <span class="model-choice-head"><ModelTaskIcon task="people" /><b>{tr('settings.faceModel')}</b></span>
                <select class="kit-select" value={settings.faceModel} onchange={(e) => applyPatch({ faceModel: e.currentTarget.value })}>
                  <option value="r50">{tr('settings.faceModelR50')}</option>
                  <option value="sface">{tr('settings.faceModelSFace')}</option>
                </select>
              </div>
              <div class="model-choice">
                <span class="model-choice-head"><ModelTaskIcon task="search" /><b>{tr('settings.searchModel')}</b></span>
                <select class="kit-select" value={settings.embeddingModel} onchange={(e) => applyPatch({ embeddingModel: e.currentTarget.value })}>
                  <option value="siglip">{tr('settings.searchModelSiglip')}</option>
                  <option value="gemma">{tr('settings.searchModelGemma')}</option>
                </select>
              </div>
              {#each shownModels as model (model.id)}
                <ModelCard
                  task={modelTask(model.id)}
                  name={featureModelLabel(model.id)}
                  status={modelCardState(model)}
                  error={model.error || ''}
                  ready={model.ready}
                  bytes={model.bytes ?? null}
                  busy={featureModelsBusy}
                  disabled={!model.offered}
                  removable={Boolean(model.removable)}
                  removeDisabled={Boolean(model.inUse || model.loading || model.compiling)}
                  labels={modelCardLabels}
                  license={model.license || ''}
                  onaction={() => downloadFeatureModels([model.id])}
                  onremove={() => (removeTarget = {
                    id: model.id,
                    name: featureModelLabel(model.id),
                    bytes: model.bytes ?? 0,
                  })}
                />
              {/each}
              {#each shownSearchModels as model (model.id)}
                <ModelCard
                  task="search"
                  name={searchModelLabel(model.id)}
                  status={modelCardState(model)}
                  ready={model.ready}
                  bytes={model.bytes || null}
                  busy={featureModelsBusy}
                  disabled={!model.active}
                  removable={Boolean(model.removable)}
                  removeDisabled={Boolean(model.inUse || model.loading || model.compiling)}
                  labels={modelCardLabels}
                  license={model.license || ''}
                  onaction={model.active ? downloadSearchModel : null}
                  onremove={() => (removeTarget = {
                    id: model.id,
                    name: searchModelLabel(model.id),
                    bytes: model.bytes ?? 0,
                  })}
                />
              {/each}
            </div>
          </article>
        </section>
        <section class="settings-category" data-settings-category="processing" data-settings-anchor="processing" tabindex="-1" hidden={category !== 'processing' || !!query.trim()} aria-label={tr('settings.processing')}>
          <article class="surface-panel">
            <p class="panel-title">{tr('settings.processing')}</p>
            <div class="setting-row">
              <SettingLabel label={tr('settings.batchSize')} help={tr('settings.batchSizeHelp')} />
              <input
                class="setting-input"
                type="number"
                min="1"
                max="128"
                value={settings.batchSize}
                onchange={(e) => numberPatch('batchSize', e.currentTarget.value, 1, 128)}
              />
            </div>
            <div class="setting-row">
              <SettingLabel label={tr('settings.threadLimit')} help={tr('settings.threadDesc')} />
              <input
                class="setting-input"
                type="number"
                min="0"
                max="64"
                value={settings.workers}
                onchange={(e) => numberPatch('workers', e.currentTarget.value, 0, 64)}
              />
            </div>
            <div class="setting-row">
              <SettingLabel label={tr('settings.hddSafeMode')} help={tr('settings.hddSafeModeHelp')} />
              <Checkbox checked={settings.hddSafe} onchange={(e) => applyPatch({ hddSafe: e.currentTarget.checked })} />
            </div>
            <div class="embedded-settings">
              <ExportPerformanceSettings
                label={tr}
                percent={settings.memoryPercent}
                onpercent={(value) => applyPatch({ memoryPercent: value })}
              />
            </div>
          </article>
        </section>
        <section class="settings-category" data-settings-category="color" data-settings-anchor="color" tabindex="-1" hidden={category !== 'color' || !!query.trim()} aria-label={tr('settings.navColor')}>
          <article class="surface-panel">
            <p class="panel-title">{tr('settings.displayCm')}</p>
            <div class="setting-row">
              <SettingLabel label={tr('settings.displayCm')} />
              <Checkbox checked={displayCm} onchange={(e) => toggleDisplayCm(e.currentTarget.checked)} />
            </div>
            {#if displayCm && displayCmStatus}
              <DisplayCmPreview status={displayCmStatus} label={tr} />
            {/if}
          </article>
          <article class="surface-panel">
            <p class="panel-title">{tr('settings.cameraProfiles')}</p>
            <div class="setting-row">
              <div>
                <b>{tr('settings.downloadCameraLooks')}</b>
                <small>{tr('settings.cameraLooksDesc')}</small>
              </div>
              <Button
                variant="secondary"
                size="sm"
                disabled={cameraAssetsBusy}
                onclick={downloadCameraLooks}
              >
                {cameraAssets?.installedLookCount
                  ? tr('settings.cameraLooksInstalledCount', { count: cameraAssets.installedLookCount })
                  : tr('settings.download')}
              </Button>
            </div>
            <div class="setting-row">
              <div>
                <b>{tr('settings.importSystemProfiles')}</b>
                <small>
                  {cameraAssets?.systemDcpAvailable
                    ? tr('settings.systemProfilesFound', { count: cameraAssets.systemDcpCount })
                    : tr('settings.systemProfilesMissing')}
                </small>
              </div>
              <Button
                variant="secondary"
                size="sm"
                disabled={cameraAssetsBusy || !cameraAssets?.systemDcpAvailable}
                onclick={importSystemProfiles}
              >
                {cameraAssets?.importedDcpCount
                  ? tr('settings.cameraProfilesImportedCount', { count: cameraAssets.importedDcpCount })
                  : tr('settings.import')}
              </Button>
            </div>
            <div class="setting-row">
              <div>
                <b>{tr('settings.importProfilesFromFolder')}</b>
                <small>{tr('settings.importProfilesFromFolderDesc')}</small>
              </div>
              <Button
                variant="secondary"
                size="sm"
                disabled={cameraAssetsBusy}
                onclick={importProfilesFromFolder}
              >
                {tr('settings.chooseFolder')}
              </Button>
            </div>
          </article>
        </section>
        <section class="settings-category" data-settings-category="previews" data-settings-anchor="previews" tabindex="-1" hidden={category !== 'previews' || !!query.trim()} aria-label={tr('settings.previews')}>

          {#if previewsCfg}
            <article class="surface-panel" tabindex="-1">
              <p class="panel-title">{tr('settings.previews')}</p>
              <div class="setting-row">
                <SettingLabel label={tr('settings.previewsLargeSize')} />
                <select
                  class="kit-select setting-select"
                  value={previewsCfg.largeTarget}
                  onchange={(e) => savePreviewsCfg({ largeTarget: Number.parseInt(e.currentTarget.value, 10) })}
                >
                  {#each PREVIEW_LARGE_TARGETS as size (size)}<option value={size}>{size}px</option>{/each}
                </select>
              </div>
              <div class="setting-row">
                <SettingLabel label={tr('settings.previewsCap')} help={tr('settings.previewsCapHelp')} />
                <input
                  class="setting-input"
                  type="number"
                  min="1"
                  max="500"
                  value={previewsCfg.capGb}
                  onchange={(e) =>
                    savePreviewsCfg({ capGb: Math.max(1, Number.parseInt(e.currentTarget.value, 10) || 1) })}
                />
              </div>
              <div class="setting-row">
                <div><b>{tr('settings.previewsSize')}</b></div>
                <strong>
                  {#if previewsStats}
                    {tr('settings.previewsSizeValue', {
                      grid: formatBytes(previewsStats.thumbBytes),
                      large: formatBytes(previewsStats.largeBytes),
                      faces: formatBytes(previewsStats.facesBytes),
                    })}
                  {:else}
                    {tr('common.loading')}
                  {/if}
                </strong>
              </div>
              <div class="setting-row">
                <div><b>{tr('settings.previewsMaintenance')}</b><small>{tr('settings.previewsMaintenanceDesc')}</small></div>
                <div class="previews-actions">
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={previewsBusy}
                    onclick={rebuildPreviews}
                  >
                    {tr('settings.previewsRebuild')}
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={previewsBusy}
                    onclick={() => (confirmPurge = true)}
                  >
                    {tr('settings.previewsPurge')}
                  </Button>
                  {#if previewsStats?.facesBytes > 0}
                    <Button variant="secondary" size="sm" disabled={previewsBusy} onclick={purgeFaceCrops}>
                      {tr('settings.previewsPurgeFaces')}
                    </Button>
                  {/if}
                </div>
              </div>
            </article>
          {/if}
        </section>
        <section class="settings-category" data-settings-category="storage" data-settings-anchor="storage" tabindex="-1" hidden={category !== 'storage' || !!query.trim()} aria-label={tr('settings.navCatalogExport')}>
          <article class="surface-panel" tabindex="-1">
            <p class="panel-title">{tr('settings.catalogTitle')}</p>
            <div class="setting-row">
              <div>
                <b>{catalogFolder.status?.name ?? ''}</b>
                <small class="catalog-path">{catalogFolder.status?.path ?? tr('common.unavailable')}</small>
              </div>
              <div class="previews-actions">
                <Button variant="secondary" size="sm" disabled={!catalogFolder.status?.path} onclick={() => openPath(catalogFolder.status.path)}>{tr('catalog.folderReveal')}</Button>
                <Button variant="secondary" size="sm" disabled={!catalogFolder.status?.path} onclick={chooseMoveTarget}>{tr('settings.catalogMove')}</Button>
              </div>
            </div>
            <CatalogPlacementNote path={catalogFolder.status?.path ?? ''} {tr} />
            {#if volumes.length}
              <div class="disk-grid">
                {#each volumes as volume (volume.volume)}
                  {@const space = volumeSpace[volume.volume]}
                  <div class="disk" class:offline={!volume.online}>
                    <svg class="disk-icon" viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="5" width="18" height="14" rx="2" /><path d="M3 14h18M7 16.5h5" /><circle cx="17" cy="16.5" r="0.8" /></svg>
                    <div class="disk-body">
                      <div class="disk-head">
                        <b>{volume.volume}</b>
                        <span class="volume-state" class:offline={!volume.online}>
                          {volume.online ? tr('settings.volumeOnline') : tr('settings.volumeOffline')}
                        </span>
                      </div>
                      <small>{volumeLine(volume)}</small>
                      {#if space?.totalBytes}
                        <span class="disk-bar" class:low={space.freeBytes / space.totalBytes < 0.1} aria-hidden="true">
                          <i style:width={`${Math.min(100, (100 * (space.totalBytes - space.freeBytes)) / space.totalBytes)}%`}></i>
                        </span>
                        <small class="disk-space">{tr('catalog.volumeFree', { size: formatBytes(space.freeBytes) })}, {formatBytes(space.totalBytes)}</small>
                      {/if}
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
            <div class="setting-row">
              <b>{tr('settings.catalogOther')}</b>
              <div class="previews-actions">
                <Button variant="secondary" size="sm" onclick={openCatalog}>{tr('settings.catalogOpen')}</Button>
                <Button variant="secondary" size="sm" onclick={() => (catalogFolder.creating = true)}>{tr('settings.catalogNew')}</Button>
              </div>
            </div>
          </article>
          <div class="storage-side">
          <article class="surface-panel" data-settings-anchor="backup" tabindex="-1">
            <div class="label-with-badge">
              <SettingLabel label={tr('settings.catalogBackup')} help={tr('settings.catalogBackupDesc')} />
            </div>
              <div class="backup-tiles">
                <button
                  type="button"
                  class="backup-tile"
                  disabled={catalogBackupBusy || !catalogFolder.status?.path}
                  onclick={() => prepareCatalogBackup()}
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16v12H4zM3 4h18v3H3zM10 11h4" /></svg>
                  <b>{tr('settings.catalogBackupNow')}</b>
                </button>
                <button
                  type="button"
                  class="backup-tile"
                  disabled={catalogBackupBusy}
                  onclick={() => prepareCatalogBackup(true)}
                >
                  <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 6h6l2 2h10v11H3zM12 11v5M9.5 13.5 12 16l2.5-2.5" /></svg>
                  <b>{tr('settings.chooseDestination')}</b>
                </button>
              </div>
              {#if catalogFolder.status?.backupsDir}
                <small class="catalog-path">{catalogFolder.status.backupsDir}</small>
                {#if catalogFolder.status.backupsBesideCatalog}
                  <small class="backup-warning"><AlertMark size={14} />{tr('settings.catalogBackupSameDisk')}</small>
                {/if}
              {/if}
              <div class="setting-row">
                <div>
                  <b>{tr('settings.catalogRestore')}</b>
                </div>
                <div class="previews-actions">
                  <select class="kit-select setting-select" bind:value={catalogRestoreMode} disabled={catalogBackupBusy}>
                    <option value="merge">{tr('settings.catalogRestoreMerge')}</option>
                    <option value="replace">{tr('settings.catalogRestoreReplace')}</option>
                  </select>
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={catalogBackupBusy}
                    onclick={prepareCatalogRestore}
                  >
                    {tr('settings.chooseBackup')}
                  </Button>
                </div>
              </div>
          </article>
          <article class="surface-panel">
            <p class="panel-title">{tr('settings.navExport')}</p>
            {#if canStartPrograms()}
            <div class="setting-row">
              <div>
                <b>{tr('settings.externalEditor')}</b>
                {#if !installedEditors.length}
                  <small title={externalEditorPath()}>{externalEditorName() || tr('settings.externalEditorNone')}</small>
                {/if}
              </div>
              <div class="previews-actions">
                {#if installedEditors.length}
                  <select
                    class="kit-select setting-select"
                    aria-label={tr('settings.externalEditor')}
                    title={externalEditorPath()}
                    value={externalEditorPath()}
                    onchange={(event) => {
                      const select = event.currentTarget;
                      const path = select.value;
                      select.value = externalEditorPath();
                      void chooseExternalEditor(path);
                    }}
                  >
                    {#if !installedEditors.includes(externalEditorPath())}
                      <option value={externalEditorPath()} disabled>{externalEditorName() || tr('settings.externalEditorNone')}</option>
                    {/if}
                    {#each installedEditors as path (path)}
                      <option value={path} title={path}>{externalEditorName(path)}</option>
                    {/each}
                  </select>
                {/if}
                <Button variant="secondary" size="sm" onclick={() => void chooseExternalEditor()}>{tr('settings.externalEditorChoose')}</Button>
              </div>
            </div>
            {/if}
            <div class="setting-row">
              <div><b>{tr('settings.trashMovedOriginals')}</b></div>
              <Checkbox checked={settings.trashMovedOriginals} onchange={(e) => applyPatch({ trashMovedOriginals: e.currentTarget.checked })} />
            </div>
            <div class="setting-row">
              <div><b>{tr('settings.secureTransfers')}</b><small>{tr('settings.secureTransfersDesc')}</small></div>
              <Checkbox checked={settings.secureTransfers} onchange={(e) => applyPatch({ secureTransfers: e.currentTarget.checked })} />
            </div>
            <div class="setting-row">
              <div>
                <b>{tr('settings.collateralPlacement')}</b>
                <small>{tr('settings.collateralPlacementDesc')}</small>
              </div>
              <select
                class="kit-select setting-select"
                value={settings.collateralPlacement}
                onchange={(e) => applyPatch({ collateralPlacement: e.currentTarget.value })}
              >
                {#each COLLATERAL_PLACEMENT as [value, key] (value)}<option {value}>{tr(key)}</option>{/each}
              </select>
            </div>
          </article>
          </div>
          <details class="surface-panel application-files">
            <summary>{tr('settings.navTechnicalFiles')}</summary>
            {#each storageRows as [key, path] (key)}
              <div class="setting-row">
                <div><b>{tr(key)}</b><small class="catalog-path">{path || tr('common.unavailable')}</small></div>
                <Button variant="secondary" size="sm" disabled={!path} onclick={() => openPath(path)}>{tr('common.open')}</Button>
              </div>
            {/each}
            <p class="setting-desc">{tr('settings.uninstallNote')}</p>

          </details>
        </section>
        <section class="settings-category" data-settings-category="plugins" data-settings-anchor="plugins" tabindex="-1" hidden={category !== 'plugins' || !!query.trim()} aria-label={tr('plugins.title')}>
          {#if visited.includes('plugins')}<PluginsSettings {tr} />{/if}
        </section>
        <section class="settings-category" data-settings-category="watermarks" data-settings-anchor="watermarks" tabindex="-1" hidden={category !== 'watermarks' || !!query.trim()} aria-label={tr('settings.navWatermarks')}>
          {#if visited.includes('watermarks')}
          <WatermarkStudio label={tr} />
          {/if}
        </section>
        <section class="settings-category" data-settings-category="shortcuts" data-settings-anchor="shortcuts" tabindex="-1" hidden={category !== 'shortcuts' || !!query.trim()} aria-label={tr('settings.navShortcuts')}>
          {#if visited.includes('shortcuts')}
          <KeyboardShortcutsSettings label={tr} />
          {/if}
        </section>
        <section class="settings-category" data-settings-category="privacy" data-settings-anchor="privacy" tabindex="-1" hidden={category !== 'privacy' || !!query.trim()} aria-label={tr('settings.navPrivacy')}>
          <article class="surface-panel">
            <p class="panel-title">{tr('settings.privacyTitle')}</p>
            <p class="setting-desc">{tr('settings.privacyDesc')}</p>
            <div class="setting-row">
              <div><b>{tr('settings.privacyGps')}</b><small>{tr('settings.privacyGpsDesc')}</small></div>
              <Checkbox checked={settings.indexGps} onchange={(e) => applyPatch({ indexGps: e.currentTarget.checked })} />
            </div>
            <div class="setting-row">
              <div><b>{tr('settings.allowOnlineMaps')}</b><small>{tr('settings.allowOnlineMapsDesc')}</small></div>
              <Checkbox ariaLabel={tr('settings.allowOnlineMaps')} checked={settings.allowOnlineMaps} onchange={(e) => applyPatch({ allowOnlineMaps: e.currentTarget.checked })} />
            </div>
            <div class="setting-row">
              <div><b>{tr('wizard.setupUpdates')}</b></div>
              <Checkbox ariaLabel={tr('wizard.setupUpdates')} checked={updateCheck.on} onchange={(e) => setUpdateChecks(e.currentTarget.checked)} />
            </div>
            <div class="setting-row">
              <div><b>{tr('settings.proxy')}</b>{#if proxyError}<small class="proxy-error" role="alert">{proxyError}</small>{/if}</div>
              <Input value={settings.proxyUrl} placeholder={tr('settings.proxySystem')} aria-label={tr('settings.proxy')} onchange={(e) => saveProxyUrl(e.currentTarget.value)} />
            </div>
            {#if settings.proxyUrl}
              <div class="setting-row">
                <div><b>{tr('settings.proxyLogin')}</b></div>
                <div class="proxy-login">
                  <Input value={settings.proxyUsername} placeholder={tr('settings.proxyUser')} aria-label={tr('settings.proxyUser')} onchange={(e) => applyPatch({ proxyUsername: e.currentTarget.value })} />
                  <Input type="password" value={settings.proxyPassword} placeholder={tr('settings.proxyPassword')} aria-label={tr('settings.proxyPassword')} onchange={(e) => applyPatch({ proxyPassword: e.currentTarget.value })} />
                </div>
              </div>
            {/if}
            <div class="setting-row">
              <div><b>{tr('catalog.gpxAction')}</b></div>
              <Button variant="secondary" size="sm" disabled={!selectionPhotoCount()} onclick={() => openGpxGeotag(Object.values(librarySelection.assets))}>
                {tr('catalog.gpxSelected', { count: selectionPhotoCount() })}
              </Button>
            </div>
            <div class="setting-row">
              <div><b>{tr('settings.privacyExportLocation')}</b><small>{tr('settings.privacyExportLocationDesc')}</small></div>
              <Checkbox ariaLabel={tr('settings.privacyExportLocation')} checked={settings.exportIdentityMetadata} onchange={(e) => applyPatch({ exportIdentityMetadata: e.currentTarget.checked })} />
            </div>
            <div class="setting-row">
              <div><b>{tr('settings.privacyConsents')}</b><small>{tr('settings.privacyConsentsDesc')}</small></div>
              <Button variant="secondary" size="sm" onclick={reopenOnboarding}>
                {tr('settings.reviewWelcomeAction')}
              </Button>
            </div>
          </article>
        </section>
        <section class="settings-category" data-settings-category="maintenance" data-settings-anchor="maintenance" tabindex="-1" hidden={category !== 'maintenance' || !!query.trim()} aria-label={tr('settings.navMaintenance')}>
          <article class="surface-panel" data-settings-anchor="background-jobs" tabindex="-1">
            <p class="panel-title">{tr('settings.backgroundJobs')}</p>
            <p class="setting-desc">{tr('settings.backgroundJobsDesc')}</p>
            <div class="embedded-settings">
              <BackgroundJobsSettings label={tr} />
            </div>
          </article>
          <article class="surface-panel">
            <p class="panel-title">{tr('settings.navReset')}</p>
          <div class="settings-footer">
            <Button variant="secondary" size="sm" onclick={() => { resetPhrase = ''; resetError = ''; confirmReset = true; }}>
              {tr('settings.resetDefaults')}
            </Button>
          </div>
          </article>
        </section>
      </div>
    </div>
  {/if}
</main>

<EditDialog
  open={confirmReset}
  title={tr('settings.navReset')}
  onclose={() => { if (!resetBusy) confirmReset = false; }}
>
  <p class="setting-desc">{tr('settings.resetBody')}</p>
  <Input
    label={tr('settings.resetType', { word: tr('settings.resetWord') })}
    bind:value={resetPhrase}
    disabled={resetBusy}
  />
  {#if resetError}<p class="reset-error" role="alert">{resetError}</p>{/if}
  {#snippet footer()}
    <Button variant="ghost" disabled={resetBusy} onclick={() => (confirmReset = false)}>{tr('common.cancel')}</Button>
    <Button variant="danger" disabled={resetBusy || resetPhrase.trim() !== tr('settings.resetWord')} onclick={resetDefaults}>
      {tr('settings.resetDefaults')}
    </Button>
  {/snippet}
</EditDialog>

<ModelRepairDialog
  open={repairOpen}
  label={repairLabel}
  onclose={() => (repairOpen = false)}
  onrepaired={refreshStatus}
/>

<EditDialog
  open={Boolean(removeTarget)}
  compact
  title={tr('settings.featureModelRemoveTitle', { name: removeTarget?.name ?? '' })}
  onclose={() => { if (!featureModelsBusy) removeTarget = null; }}
>
  {#if removeTarget?.bytes}
    <p class="setting-desc">{formatBytes(removeTarget.bytes)}</p>
  {/if}
  {#snippet footer()}
    <Button variant="ghost" size="sm" disabled={featureModelsBusy} onclick={() => (removeTarget = null)}>
      {tr('common.cancel')}
    </Button>
    <HoldButton disabled={featureModelsBusy} onconfirm={confirmRemoveModel}>
      {tr('settings.featureModelRemoveHold')}
    </HoldButton>
  {/snippet}
</EditDialog>

<Modal
  open={confirmPurge}
  kicker={tr('settings.previews')}
  title={tr('settings.previewsPurgeConfirmTitle')}
  message={tr('settings.previewsPurgeConfirmBody')}
  confirmLabel={tr('settings.previewsPurge')}
  cancelLabel={tr('common.cancel')}
  onconfirm={purgePreviews}
  oncancel={() => (confirmPurge = false)}
/>

<Modal
  open={confirmCatalogBackup}
  kicker={tr('settings.catalogBackup')}
  title={tr('settings.catalogBackupConfirmTitle')}
  message={tr('settings.catalogBackupConfirmBody', {
    size: formatBytes(catalogBackupEstimate?.estimatedBytes),
    rows: backupRows(catalogBackupEstimate),
    collections: catalogBackupEstimate?.collectionFiles || 0,
  })}
  checkboxLabel={catalogBackupDestination ? tr('settings.catalogBackupRemember') : ''}
  checkboxChecked={rememberCatalogBackupFolder}
  oncheckboxchange={(event) => (rememberCatalogBackupFolder = event.currentTarget.checked)}
  confirmLabel={tr('settings.catalogBackupCreate')}
  cancelLabel={tr('common.cancel')}
  onconfirm={createCatalogBackup}
  oncancel={() => (confirmCatalogBackup = false)}
/>

<Modal
  open={confirmCatalogRestore}
  kicker={tr('settings.catalogRestore')}
  title={tr('settings.catalogRestoreConfirmTitle')}
  message={tr('settings.catalogRestoreConfirmBody', {
    mode: tr(`settings.catalogRestore${catalogRestoreMode === 'replace' ? 'Replace' : 'Merge'}`),
    rows: backupRows(catalogRestoreInspection),
    collections: catalogRestoreInspection?.collectionFiles || 0,
  })}
  confirmLabel={tr('settings.catalogRestore')}
  cancelLabel={tr('common.cancel')}
  onconfirm={restoreCatalogBackup}
  oncancel={() => (confirmCatalogRestore = false)}
/>

<style>
  .page {

    display: block;

    padding-bottom: var(--space-xl);

  }
  .settings-layout {
    display: grid;
    grid-template-columns: 15rem minmax(0, 1fr);
    gap: var(--space-xl);
    max-width: 112rem;
    margin-inline: auto;
    align-items: start;
  }
  /* top: 0, not a gap: WebKitGTK measures sticky offsets from the scroller's
     inner padding edge, so any gap pushed the sidebar down on every category
     long enough to scroll and left it in place on the short ones. */
  .settings-sidebar {
    position: sticky;
    top: 0;
    padding: var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-elevated);
  }
  /* The accent the Collection sidebar wears: red fading into the panel. */
  .settings-sidebar::before {
    content: '';
    position: absolute;
    inset: 0 0 auto 0;
    height: var(--space-3xs);
    border-radius: var(--radius-sm) var(--radius-sm) 0 0;
    background: linear-gradient(90deg, var(--primary), var(--bg-elevated));
    opacity: 0.9;
    pointer-events: none;
  }
  .sidebar-title {
    margin: var(--space-xs) var(--space-sm) var(--space-md);
    color: var(--primary);
    font: 700 var(--fs-sm) / 1.4 var(--mono);
    text-transform: uppercase;
  }
  .settings-content {
    min-width: 0;
  }
  .settings-search {
    width: min(100%, 30rem);
    margin-bottom: var(--space-md);
  }
  .settings-category {
    display: grid;
    gap: var(--space-md);
    min-width: 0;
  }
  .settings-category[hidden] {
    display: none;
  }
  .settings-category:focus {
    outline: none;
  }
  .settings-category :global([data-settings-anchor]) {
    scroll-margin-top: var(--space-md);
  }
  .runtime-table {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: var(--space-2xs) var(--space-lg);
    margin: var(--space-sm) 0 0;
    font: var(--fs-xs) / 1.4 var(--mono);
  }
  .runtime-table dt {
    color: var(--text-muted);
  }
  .runtime-table dd {
    margin: 0;
    color: var(--text-bright);
  }
  .runtime-table .chain {
    margin-top: var(--space-xs);
    padding-top: var(--space-sm);
    border-top: 1px solid var(--border);
  }
  .system-side {
    display: grid;
    gap: var(--space-md);
    min-width: 0;
  }
  .troubleshoot {
    display: grid;
    gap: var(--space-sm);
  }
  .troubleshoot .panel-title {
    margin: 0;
  }
  .trouble-head {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-xs) 0;
    color: var(--text-bright);
    font-size: var(--fs-md);
  }
  .trouble-mark {
    color: var(--warning);
  }
  .check-results {
    grid-column: 1 / -1;
  }
  .provider-arrow {
    width: 1em;
    height: 1em;
    margin: 0 var(--space-3xs);
    vertical-align: -0.125em;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .setting-row > div {
    min-width: 0;
  }
  .path-text {
    overflow-wrap: anywhere;
  }
  .setting-desc {
    max-width: 75ch;
  }

  .previews-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-2xs);
  }
  .muted {
    color: var(--text-muted);
    font-size: var(--fs-xs);
  }
  .surface-panel {
    min-width: 0;
    position: relative;
    padding: var(--space-md);
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .settings-footer {
    display: flex;
    justify-content: flex-end;
  }
  .panel-title {
    margin: 0 0 var(--space-sm);
    color: var(--primary);
    font-size: var(--fs-sm);
    font-weight: 700;
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }
  .setting-row,
  .embedded-settings :global(.setting-row) {
    display: grid;
    /* The label never narrows past its longest word, so a long value wraps
       beside it instead of running under it. */
    grid-template-columns: minmax(min-content, 1fr) minmax(0, auto);
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-sm) 0;
    border-top: 1px solid var(--border);
  }
  .model-tally {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: baseline;
    column-gap: var(--space-sm);
    row-gap: var(--space-2xs);
    padding: var(--space-sm) 0;
    border-top: 1px solid var(--border);
  }
  .model-tally strong {
    color: var(--text-bright);
    font: 700 var(--fs-xl) / 1 var(--mono);
  }
  .model-tally strong span {
    color: var(--text-muted);
    font-size: var(--fs-md);
  }
  .model-tally small {
    color: var(--text-muted);
    font: var(--fs-xs) / 1.4 var(--mono);
  }
  .model-tally progress {
    grid-column: 1 / -1;
    width: 100%;
    height: var(--space-2xs);
    appearance: none;
    border: 0;
    border-radius: var(--radius-sm);
    background: var(--bg-input);
    overflow: hidden;
  }
  .model-tally progress::-webkit-progress-bar {
    background: var(--bg-input);
  }
  .model-tally progress::-webkit-progress-value {
    background: var(--primary);
  }
  .model-tally progress::-moz-progress-bar {
    background: var(--primary);
  }
  .models-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
  }
  .models-head .panel-title {
    margin: 0;
  }
  .models-actions {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
  }
  .models-note {
    margin: 0 0 var(--space-xs);
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.4 var(--mono);
  }
  /* Four a row: the choices among models first, then every model. */
  .model-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: var(--space-sm);
    margin-top: var(--space-sm);
  }
  .model-choice {
    display: grid;
    align-content: start;
    gap: var(--space-2xs);
    min-width: 0;
    padding: var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-elevated);
  }
  .model-choice-head {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
    color: var(--text);
  }
  .model-choice b {
    overflow: hidden;
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.3 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .model-choice select {
    width: 100%;
  }
  .model-choice small {
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.4 var(--mono);
  }
  @media (max-width: 68rem) {
    .model-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
  .catalog-path {
    margin-top: var(--space-3xs);
    overflow-wrap: anywhere;
    font-family: var(--mono);
  }
  .backup-warning {
    display: flex;
    align-items: flex-start;
    gap: var(--space-xs);
    margin-top: var(--space-xs);
    color: var(--warning);
  }
  .volume-state {
    color: var(--text-muted);
    font: var(--fs-xs) / 1.4 var(--mono);
    white-space: nowrap;
  }
  .volume-state.offline {
    color: var(--warning);
  }
  .disk-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(15rem, 1fr));
    gap: var(--space-xs);
    padding: var(--space-sm) 0;
    border-top: 1px solid var(--border);
  }
  .disk {
    display: flex;
    gap: var(--space-sm);
    padding: var(--space-sm);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .disk.offline {
    opacity: 0.6;
  }
  .disk-icon {
    flex: none;
    width: var(--space-xl);
    height: var(--space-xl);
    color: var(--text-muted);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .disk-body {
    display: grid;
    flex: 1;
    gap: var(--space-3xs);
    min-width: 0;
  }
  .disk-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-xs);
  }
  .disk-head b {
    color: var(--text-bright);
    font: 700 var(--fs-md) / 1.2 var(--mono);
  }
  .disk-bar {
    display: block;
    height: 6px;
    margin-top: var(--space-2xs);
    overflow: hidden;
    background: var(--border);
    border-radius: var(--radius-pill);
  }
  .disk-bar i {
    display: block;
    height: 100%;
    background: var(--text-muted);
  }
  .disk-bar.low i {
    background: var(--error);
  }
  .disk-space {
    font-family: var(--mono);
    font-variant-numeric: tabular-nums;
  }
  .storage-side {
    display: grid;
    gap: var(--space-md);
    min-width: 0;
  }
  .backup-tiles {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-xs);
    margin: var(--space-sm) 0;
  }
  .backup-tile {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: var(--space-2xs);
    min-height: calc(var(--space-xl) * 4);
    padding: var(--space-md);
    color: var(--text);
    text-align: center;
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    cursor: pointer;
    transition: border-color var(--dur-fast) var(--ease-hover), color var(--dur-fast) var(--ease-hover);
  }
  .backup-tile:not(:disabled):hover,
  .backup-tile:focus-visible {
    color: var(--text-bright);
    border-color: var(--primary);
    outline: none;
  }
  .backup-tile:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
  .backup-tile svg {
    width: calc(var(--space-xl) * 1.5);
    height: calc(var(--space-xl) * 1.5);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.3;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .backup-tile b {
    font: 700 var(--fs-xs) / 1.2 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }
  .backup-tile small {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  .language-picker {
    width: min(100%, 16rem);
  }
  /* A setting whose control needs the whole width under its label. */
  .setting-stack {
    display: grid;
    justify-items: start;
    gap: var(--space-xs);
    padding: var(--space-sm) 0;
    border-top: 1px solid var(--border);
  }
  .setting-stack > :global(.theme-grid) {
    justify-self: stretch;
  }
  .provider-summary {
    display: grid;
    justify-items: end;
    gap: var(--space-3xs);
    text-align: right;
  }
  .setting-row:first-of-type {
    border-top: 0;
  }
  .setting-row b,
  .embedded-settings :global(.setting-row b) {
    display: block;
    color: var(--text-bright);
    font-size: var(--fs-sm);
  }
  .setting-row small,
  .embedded-settings :global(.setting-row small) {
    display: block;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  .label-with-badge {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
  }
  .engine-intro {
    max-width: 820px;
    margin: 0 0 var(--space-md);
  }
  .engine-grid {
    display: grid;
    gap: var(--space-2xs);
    margin-bottom: var(--space-2xs);
  }
  .engine-slot {
    display: grid;
    min-width: 0;
  }
  .engine-slot.insert-before {
    box-shadow: 0 calc(-1 * var(--space-3xs)) 0 0 var(--primary);
  }
  .engine-slot.insert-after {
    box-shadow: 0 var(--space-3xs) 0 0 var(--primary);
  }
  .engine-order-state {
    margin: 0 0 var(--space-2xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  .engine-order-state.error {
    color: var(--error);
  }
  .dml-hint {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    margin: 0 0 var(--space-2xs);
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
  .dml-hint span {
    flex: 1;
  }
  .dml-hint-action {
    padding: var(--space-3xs) var(--space-2xs);
    border: 1px solid var(--border);
    color: var(--text-muted);
    background: none;
    font-size: var(--fs-2xs);
    cursor: pointer;
  }
  .dml-hint-action:hover {
    color: var(--text-bright);
  }
  @media (max-width: 68rem) {
    .settings-layout {
      grid-template-columns: 12rem minmax(0, 1fr);
      gap: var(--space-md);
    }
      .settings-search {
      width: 100%;
    }
    .setting-row, .embedded-settings :global(.setting-row) {
      grid-template-columns: minmax(0, 1fr);
    }
    .previews-actions {
      justify-content: flex-start;
    }
  }
  @media (max-width: 42rem) {
    .settings-layout {
      grid-template-columns: minmax(0, 1fr);
    }
    .settings-sidebar {
      position: static;
    }
  }
  .settings-category[data-settings-category="system"] {
    grid-template-columns: minmax(0, 1fr) 18rem;
    align-items: start;
  }
  .settings-category[data-settings-category="ai"] {
    grid-template-columns: minmax(0, 1fr) minmax(18rem, 26rem);
    align-items: start;
  }
  .system-summary .runtime-table {
    grid-template-columns: minmax(0, max-content) minmax(0, 1fr);
    overflow-wrap: anywhere;
  }
  .settings-category[data-settings-category="appearance"],
  .settings-category[data-settings-category="processing"],
  .settings-category[data-settings-category="privacy"],
  .settings-category[data-settings-category="color"],
  .settings-category[data-settings-category="previews"] {
    max-width: 48rem;
  }
  .accessibility-settings {
    margin-top: var(--space-md);
    padding-top: var(--space-md);
    border-top: 1px solid var(--border);
  }
  /* Folded by default, titled like every other panel. */
  .application-files summary {
    color: var(--primary);
    font: 700 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
    cursor: pointer;
  }
  .application-files[open] summary {
    margin-bottom: var(--space-sm);
  }
  .reset-error, .setting-row small.proxy-error { color: var(--error); }
  .proxy-login {
    display: flex;
    gap: var(--space-md);
  }
  @media (min-width: 85rem) {
    .settings-category[data-settings-category="storage"],
    .settings-category[data-settings-category="maintenance"] {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      align-items: start;
    }
    .application-files {
      grid-column: 1 / -1;
    }
  }
  @media (max-width: 68rem) {
    .settings-category[data-settings-category="system"],
    .settings-category[data-settings-category="ai"] { grid-template-columns: minmax(0, 1fr); }
  }

  .settings-about {
    display: flex;
    min-height: calc(var(--space-xl) * 8);
  }
</style>
