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

export const SETTINGS_SECTIONS = [
  {
    id: 'system', icon: 'info',
    title: 'settings.systemBuild', description: 'settings.navSystemDesc',
    terms: ['settings.systemBuild', 'home.about', 'home.manifesto', 'home.aboutLicense', 'home.aboutNotices', 'settings.troubleshoot', 'settings.checkRun', 'settings.repair.title'],
  },
  {
    id: 'storage', icon: 'folder',
    title: 'settings.navCatalogExport', description: 'settings.navCatalogExportDesc',
    terms: [
      'settings.catalogTitle', 'settings.catalogMove', 'settings.catalogOpen', 'settings.catalogNew',
      'settings.catalogBackup', 'settings.catalogRestore',
      'settings.trashMovedOriginals', 'settings.secureTransfers', 'settings.collateralPlacement', 'settings.logDir',
      'settings.modelsDir', 'settings.appDataDir', 'settings.styleLibraryFile',
    ],
  },
  {
    id: 'appearance', icon: 'sun',
    title: 'settings.navAppearance', description: 'settings.navAppearanceDesc',
    terms: [
      'settings.skin', 'settings.language', 'settings.uiMotion', 'settings.appIcon', 'settings.nativeTitleBar',
      'a11y.title', 'a11y.highContrast', 'a11y.uiScale', 'a11y.colorblind',
    ],
  },
  {
    id: 'ai', icon: 'monitor',
    title: 'settings.navGpuEngines', description: 'settings.navGpuEnginesDesc',
    terms: [
      'settings.runtimeCudaTitle', 'settings.runtimeVulkanTitle', 'settings.runtimeDirectmlTitle',
      'settings.activeProvider',
    ],
  },
  {
    id: 'models', icon: 'sparkle',
    title: 'settings.navAiModels', description: 'settings.navAiModelsDesc',
    terms: [
      'settings.featureModels', 'settings.masks', 'settings.subjectModel', 'settings.aiDenoiseModel',
      'settings.searchModel',
    ],
  },
  {
    id: 'processing', icon: 'sliders',
    title: 'settings.processing', description: 'settings.navProcessingDesc',
    terms: [
      'settings.batchSize', 'settings.threadLimit', 'settings.hddSafeMode',
      'settings.memoryShare', 'settings.exportPerfGpu',
    ],
  },
  {
    id: 'color', icon: 'camera',
    title: 'settings.navColor', description: 'settings.navColorDesc',
    terms: [
      'settings.displayCm', 'settings.downloadCameraLooks', 'settings.importSystemProfiles',
      'settings.systemProfilesFound', 'settings.importProfilesFromFolder',
    ],
  },
  {
    id: 'previews', icon: 'photo',
    title: 'settings.previews', description: 'settings.navPreviewsDesc',
    terms: ['settings.previewsCap', 'settings.previewsLargeSize', 'settings.previewsPurge', 'settings.previewsRebuild'],
  },
  {
    id: 'plugins', icon: 'layers',
    title: 'plugins.title', description: 'plugins.browse',
    terms: ['plugins.title', 'plugins.installFolder', 'plugins.upscale'],
  },
  {
    id: 'watermarks', icon: 'layers',
    title: 'settings.navWatermarks', description: 'settings.navWatermarksDesc',
    terms: ['settings.watermark', 'settings.watermarkDesc'],
  },
  {
    id: 'shortcuts', icon: 'keyboard',
    title: 'settings.navShortcuts', description: 'settings.navShortcutsDesc',
    terms: ['settings.keyboardShortcuts', 'settings.keyboardShortcutsDesc'],
  },
  {
    id: 'privacy', icon: 'eyeOff',
    title: 'settings.navPrivacy', description: 'settings.navPrivacyDesc',
    terms: ['settings.privacyGps', 'catalog.gpxAction', 'settings.allowOnlineMaps', 'settings.proxy', 'settings.privacyConsents', 'settings.privacyConsentsDesc'],
  },
  {
    id: 'maintenance', icon: 'settings',
    title: 'settings.navMaintenance', description: 'settings.navMaintenanceDesc',
    terms: ['settings.backgroundJobs', 'settings.resetDefaults'],
  },
];

export const SETTINGS_ANCHORS = {
  storage: 'storage', previews: 'previews', 'background-jobs': 'maintenance', backup: 'storage',
  plugins: 'plugins', watermarks: 'watermarks', shortcuts: 'shortcuts', masks: 'models',
};
