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

export const SCOPE_TYPES = Object.freeze(['waveform', 'parade', 'vectorscope']);
export const HISTOGRAM_VIEWS = Object.freeze(['overlay', 'luma', 'channels']);
export const DEFAULT_SCOPES_SETTINGS = Object.freeze({
  histogramView: 'overlay',
  scopeType: 'waveform',
  showSkinToneGuide: true,
  clipHighlights: false,
  clipShadows: false,
});

const STORAGE_KEY = 'redlnx.manualEdit.scopes.workspace.v2';

export function normalizeScopesSettings(value) {
  return {
    histogramView: HISTOGRAM_VIEWS.includes(value?.histogramView)
      ? value.histogramView
      : DEFAULT_SCOPES_SETTINGS.histogramView,
    scopeType: SCOPE_TYPES.includes(value?.scopeType)
      ? value.scopeType
      : DEFAULT_SCOPES_SETTINGS.scopeType,
    showSkinToneGuide: true,
    clipHighlights: value?.clipHighlights === true,
    clipShadows: value?.clipShadows === true,
  };
}

export function loadScopesSettings(storage = globalThis.localStorage) {
  try {
    return normalizeScopesSettings(JSON.parse(storage?.getItem(STORAGE_KEY) ?? 'null'));
  } catch (_) {
    return normalizeScopesSettings(null);
  }
}

export function saveScopesSettings(settings, storage = globalThis.localStorage) {
  const normalized = normalizeScopesSettings(settings);
  try {
    storage?.setItem(STORAGE_KEY, JSON.stringify(normalized));
  } catch (_) {}
  return normalized;
}

// Histogram and video scopes are separate sidebar sections: each open one
// asks for its own buckets, so a histogram-only rail never pays for a scope.
export function scopeDemand(settings, histogramOpen = true, scopesOpen = histogramOpen) {
  return {
    histogram: histogramOpen,
    waveform: scopesOpen && (settings.scopeType === 'waveform' || settings.scopeType === 'parade'),
    vectorscope: scopesOpen && settings.scopeType === 'vectorscope',
  };
}
