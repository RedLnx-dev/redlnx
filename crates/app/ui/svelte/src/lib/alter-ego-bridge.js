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

// Frontend adapter for the "Your Smart Alter Ego" backend contract.
// Arguments use camelCase; responses use snake_case, except the top level of
// `get_style_learning`, which is camelCase.
import { invoke } from '../../core/tauri.js';
import { displayGenre } from '../../features/packs/detail.helpers.js';
import { refreshStyles } from './styles-bridge.js';

export const PERSONAL_STYLE_ID = 'personal';

const DEFAULT_ADAPTIVE_LEVERS = new Set([
  'exposure',
  'highlights',
  'shadows',
  'whites',
  'blacks',
  'temperature',
  'tint',
]);

// Only packs that learn (`learning` not null) and the Personal Base have one.
export const loadStyleLearning = (packId) => invoke('get_style_learning', { packId });

export async function resetStyleLearning(packId, levers = null) {
  await invoke('reset_style_learning', levers?.length ? { packId, levers } : { packId });
  refreshStyles();
}

export async function setStyleAutoFlags(packId, { inSmartAuto, learning } = {}) {
  const args = { packId };
  if (inSmartAuto !== undefined) args.inSmartAuto = inSmartAuto;
  if (learning !== undefined) args.learning = learning;
  await invoke('set_style_auto_flags', args);
  refreshStyles();
}

export async function lockStyle(packId) {
  await invoke('lock_style', { packId });
  refreshStyles();
}

export async function restoreStyleVersion(packId, versionId) {
  await invoke('restore_style_version', { packId, versionId });
  refreshStyles();
}

export const loadPersonalStyleDetail = () => invoke('get_personal_style_detail');

export const loadTrainInvitation = () => invoke('train_invitation');

export const styleInSmartAuto = (style) => Boolean(style?.in_smart_auto);

/// `"on"`, `"locked"`, or null for a style that does not learn.
export const styleLearningMode = (style) => style?.learning ?? null;

export function styleManualCount(style) {
  const value = Number(style?.manual_apply_count ?? 0);
  return Number.isFinite(value) && value > 0 ? value : 0;
}

export function styleRecentSummary(style) {
  const recent = style?.recent;
  if (!recent) return { photos: 0, sets: 0, updatedAt: null };
  return {
    photos: Number(recent.photos || 0),
    sets: Number(recent.sets || 0),
    updatedAt: recent.updated_at || null,
  };
}

export function sceneLabel(sceneKey, t) {
  if (!sceneKey) return '';
  const key = `train.deepProgress.scene.${sceneKey}`;
  const translated = t(key);
  return translated === key ? sceneKey : translated;
}

export function formatGenreSummary(style, t, maxItems = 2) {
  const summary = Array.isArray(style?.genre_summary) ? style.genre_summary : [];
  if (summary.length) {
    const top = [...summary]
      .filter((item) => item?.scene && Number(item.share || 0) > 0)
      .sort((a, b) => Number(b.share || 0) - Number(a.share || 0))
      .slice(0, maxItems)
      .map((item) => sceneLabel(item.scene, t));
    if (top.length) return top.join(', ');
  }
  return displayGenre(style?.genre) || style?.genre || '';
}

export function adaptiveLeverSet(detail) {
  if (Array.isArray(detail?.adaptive_levers) && detail.adaptive_levers.length) {
    return new Set(detail.adaptive_levers);
  }
  return DEFAULT_ADAPTIVE_LEVERS;
}

/// Maps a style's EV light distribution (or shooting ISO fallback) to a 0..1
/// axis from dark/high-ISO (0) to bright daylight (1).
export function normalizedLightBand(style) {
  const dist = style?.light_distribution;
  if (dist && Number.isFinite(dist.mean)) {
    const mean = Math.max(0.1, Math.min(0.9, (Number(dist.mean) - 1) / 14));
    const std = Number.isFinite(dist.std) ? Math.max(0.08, Math.min(0.28, Number(dist.std) / 14)) : 0.14;
    return { mean, std, evMean: Number(dist.mean), evStd: Number(dist.std || 0) };
  }
  const highIso = Number(style?.shooting_summary?.high_iso_pct);
  if (Number.isFinite(highIso)) {
    const mean = Math.max(0.14, Math.min(0.86, 1 - highIso / 100));
    return { mean, std: 0.15, evMean: null, evStd: null };
  }
  return { mean: 0.5, std: 0.18, evMean: null, evStd: null };
}

/// The response of `get_style_learning` as one group per kind of develop,
/// colour or black-and-white (`{ id, isBw, levers, waiting }`), of the style
/// `styleId` of the pack, or of each style without one; the empty ones left out.
export function normalizeLearningGroups(raw, styleId = null) {
  const styles = raw?.styles || [];
  return (styleId ? styles.filter((entry) => entry.styleId === styleId) : styles).flatMap(({ styleId, correction }) =>
    [
      { id: `${styleId}:colour`, isBw: false, ...correction.colour },
      { id: `${styleId}:black_white`, isBw: true, ...correction.black_white },
    ].filter((group) => group.levers.length || group.waiting.length),
  );
}

export function formatShiftValue(key, shift) {
  const num = Number(shift || 0);
  if (!Number.isFinite(num)) return '0';
  const sign = num > 0 ? '+' : '';
  if (key === 'exposure') return `${sign}${num.toFixed(2)} EV`;
  if (key === 'temperature' || key === 'temp' || key === 'warmth') return `${sign}${Math.round(num)} mired`;
  return `${sign}${Math.round(num)}`;
}
