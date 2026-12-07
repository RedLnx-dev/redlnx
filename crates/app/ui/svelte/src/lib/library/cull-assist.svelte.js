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

import { analyzeCull, autoCullAssist, onCullProgress, recordCullChoices } from '../library-bridge.js';

// Declared threshold for the contextual queue gesture: above this many
// photos the queue button asks for an explicit confirmation first.
export const CULL_QUEUE_CONFIRM_THRESHOLD = 500;

/// Faces that make a posed group.
const GROUP_SUBJECTS = 3;

const KEEP_ACTION_KEY = 'redlnx.cull.keepAction';
const CUT_ACTION_KEY = 'redlnx.cull.cutAction';

export const CULL_TABS = ['keep', 'uncertain', 'alternatives', 'rejects', 'all'];
export const CULL_KEEP_ACTIONS = ['none', 'pick', 'star2', 'star3', 'star5'];
export const CULL_CUT_ACTIONS = ['none', 'reject', 'star1'];

function readPref(key, allowed, fallback) {
  try {
    const saved = localStorage.getItem(key);
    return allowed.includes(saved) ? saved : fallback;
  } catch {
    return fallback;
  }
}

function storePref(key, value) {
  try {
    localStorage.setItem(key, value);
  } catch {
    return;
  }
}

export const cullAssist = $state({
  // Verdicts are available for the photos of `scope`.
  active: false,
  scope: '',
  // Inline Smart Cull deck is open for `scope` (even before first analysis).
  open: false,
  // Scope queued to open inline once its browser finishes loading.
  pendingOpen: '',
  tab: 'keep',
  groupsOnly: false,
  // Non-empty when the inline A/B Burst Review stage is open on a series.
  compareSeries: '',
  compareFocusPath: '',
  keepAction: readPref(KEEP_ACTION_KEY, CULL_KEEP_ACTIONS, 'pick'),
  cutAction: readPref(CUT_ACTION_KEY, CULL_CUT_ACTIONS, 'reject'),
  includeUncertainInCut: false,
  loading: false,
  analyzing: false,
  progress: { current: 0, total: 0 },
  // Scope photos in view order, and the verdict per path.
  hits: [],
  proposals: {},
  // Session overrides per path: 'keep' | 'drop' (omitted = follow engine verdict).
  decisions: {},
  scored: 0,
  unscored: 0,
});

// The first path of each series: its index shifts when the scope reloads,
// its members do not.
let seriesLeads = {};
// Grading saved during the session, newer than the scope photos in `hits`.
const savedGrading = new Map();

export function setCullLoading(loading) {
  cullAssist.loading = Boolean(loading);
}

export function setCullAssist(report, { hits = [], scope = '', open = cullAssist.open } = {}) {
  const proposals = {};
  seriesLeads = {};
  for (const proposal of report?.proposals || []) {
    proposals[proposal.path] = proposal;
    const lead = seriesLeads[proposal.series];
    if (proposal.series && (!lead || proposal.path < lead)) seriesLeads[proposal.series] = proposal.path;
  }
  const sameScope = scope === cullAssist.scope;
  if (!sameScope) {
    cullAssist.decisions = {};
    cullAssist.tab = 'keep';
    cullAssist.groupsOnly = false;
    cullAssist.compareSeries = '';
    cullAssist.compareFocusPath = '';
  }
  const requested = Boolean(scope && cullAssist.pendingOpen === scope);
  if (requested) cullAssist.pendingOpen = '';
  cullAssist.scope = scope;
  cullAssist.hits = hits.map((hit) => withSavedGrading(hit));
  cullAssist.proposals = proposals;
  cullAssist.scored = report?.scored ?? 0;
  cullAssist.unscored = report?.unscored ?? 0;
  cullAssist.active = cullAssist.scored > 0;
  cullAssist.open = requested || (sameScope && Boolean(open));
}

export function clearCullAssist() {
  cullAssist.active = false;
  cullAssist.scope = '';
  cullAssist.open = false;
  cullAssist.loading = false;
  cullAssist.compareSeries = '';
  cullAssist.compareFocusPath = '';
  cullAssist.hits = [];
  cullAssist.proposals = {};
  cullAssist.decisions = {};
  cullAssist.tab = 'keep';
  cullAssist.groupsOnly = false;
  cullAssist.scored = 0;
  cullAssist.unscored = 0;
}

export function setCullOpen(open) {
  cullAssist.open = Boolean(open);
  if (!open) {
    cullAssist.pendingOpen = '';
    cullAssist.compareSeries = '';
    cullAssist.compareFocusPath = '';
  }
}

export function openCullCompare(series, focusPath = '') {
  if (!series) return;
  cullAssist.compareSeries = series;
  cullAssist.compareFocusPath = focusPath || '';
}

export function closeCullCompare() {
  cullAssist.compareSeries = '';
  cullAssist.compareFocusPath = '';
}

export function requestOpenSmartCull(scope) {
  const key = String(scope ?? '');
  if (!key) return;
  if (cullAssist.scope === key) {
    cullAssist.open = true;
    cullAssist.pendingOpen = '';
  } else {
    cullAssist.pendingOpen = key;
  }
}

export function setCullTab(tab) {
  if (!CULL_TABS.includes(tab)) return;
  cullAssist.tab = tab;
  cullAssist.compareSeries = '';
  cullAssist.compareFocusPath = '';
}

export function toggleCullGroups() {
  cullAssist.groupsOnly = !cullAssist.groupsOnly;
}

export function setCullKeepAction(action) {
  if (!CULL_KEEP_ACTIONS.includes(action)) return;
  cullAssist.keepAction = action;
  storePref(KEEP_ACTION_KEY, action);
}

export function setCullCutAction(action) {
  if (!CULL_CUT_ACTIONS.includes(action)) return;
  cullAssist.cutAction = action;
  storePref(CUT_ACTION_KEY, action);
}

export function setCullIncludeUncertain(include) {
  cullAssist.includeUncertainInCut = Boolean(include);
}

function engineBucket(proposal) {
  if (!proposal) return 'keep';
  if (proposal.role === 'reject' || (!proposal.role && proposal.reject)) return 'rejects';
  if (proposal.role === 'uncertain') return 'uncertain';
  if (proposal.role === 'alternative') return 'alternatives';
  return 'keep';
}

function applyDecisionMap(updates) {
  const next = { ...cullAssist.decisions };
  for (const [path, mode] of updates) {
    if (!path) continue;
    const proposal = cullAssist.proposals[path] || null;
    if (mode === 'keep') {
      if (engineBucket(proposal) === 'keep') delete next[path];
      else next[path] = 'keep';
    } else if (mode === 'drop') {
      if (engineBucket(proposal) !== 'keep') delete next[path];
      else next[path] = 'drop';
    }
  }
  cullAssist.decisions = next;
}

export function keepCullPhoto(path) {
  applyDecisionMap([[path, 'keep']]);
}

export function dropCullPhoto(path) {
  applyDecisionMap([[path, 'drop']]);
}

/// Logs explicit Smart Cull decisions when the user commits without writing
/// flags/stars for those photos (e.g. only one side marked, Batch Edit, or
/// Collection). Uses an explicit `final_pick` (1 keep, -1 drop) so the choice
/// is never recorded as an ambiguous `0/0` row.
export function logCullSessionDecisions(entries, kind) {
  if (!cullAssist.active || !cullAssist.open) return;
  const pickFlag = kind === 'keep' ? 1 : -1;
  const assets = (entries || [])
    .map((entry) => entry?.asset ?? entry)
    .filter((asset) => asset?.path && cullAssist.decisions[asset.path])
    .map((asset) => {
      const current = withSavedGrading(asset);
      if (current.rating || current.pick || current.reject) return current;
      return { ...current, pick: pickFlag === 1, reject: pickFlag === -1 };
    });
  if (assets.length) logCullChoices(assets);
}

/// Keeps the inline Smart Cull grid visually in sync with newly saved grading.
export function reflectCullGrading(updated) {
  const list = Array.isArray(updated) ? updated : Object.values(updated || {});
  if (!list.length || !cullAssist.hits.length) return;
  const byId = new Map();
  for (const asset of list) {
    const key = asset?.variant_id || asset?.asset_id;
    if (key) byId.set(String(key), asset);
    if (asset?.path) {
      savedGrading.set(asset.path, {
        rating: asset.rating ?? null,
        pick: Boolean(asset.pick),
        reject: Boolean(asset.reject),
        color_label: asset.color_label ?? null,
      });
    }
  }
  let changed = false;
  const next = cullAssist.hits.map((hit) => {
    const fresh = byId.get(String(hit.variant_id || hit.asset_id));
    if (!fresh) return hit;
    changed = true;
    return {
      ...hit,
      rating: fresh.rating ?? null,
      pick: Boolean(fresh.pick),
      reject: Boolean(fresh.reject),
      color_label: fresh.color_label ?? null,
    };
  });
  if (changed) cullAssist.hits = next;
}

/// Runs foreground cull analysis for the active scope, updates live progress,
/// and reloads verdicts into `cullAssist` once complete.
export async function runCullAnalysis() {
  const scope = cullAssist.scope;
  const hits = cullAssist.hits;
  const paths = hits.map((hit) => hit.path).filter(Boolean);
  if (cullAssist.analyzing || !paths.length) return false;
  cullAssist.analyzing = true;
  cullAssist.progress = { current: 0, total: paths.length };
  const unlisten = await onCullProgress((payload) => {
    cullAssist.progress = {
      current: Number(payload?.current) || 0,
      total: Number(payload?.total) || paths.length,
    };
  });
  try {
    await analyzeCull(paths);
    const report = await autoCullAssist(paths);
    if (cullAssist.scope === scope) {
      setCullAssist(report, { hits, scope, open: true });
    }
    return true;
  } finally {
    unlisten?.();
    cullAssist.analyzing = false;
  }
}

/// The scope photo with the grading saved for it during the session.
export function withSavedGrading(asset) {
  return { ...asset, ...savedGrading.get(asset.path) };
}

/// One `cull_choice` row per proposed photo, per saved gesture, with its
/// resulting grading. `quality_score` = rank in its series (1 = best).
export function logCullChoices(assets) {
  for (const asset of assets) {
    if (asset?.path) {
      savedGrading.set(asset.path, {
        rating: asset.rating ?? null,
        pick: Boolean(asset.pick),
        reject: Boolean(asset.reject),
        color_label: asset.color_label ?? null,
      });
    }
  }
  if (!cullAssist.active || !cullAssist.open) return;
  const items = [];
  for (const asset of assets) {
    const proposal = cullAssist.proposals[asset?.path];
    if (!proposal) continue;
    items.push({
      raw_path: asset.path,
      burst: proposal.series ? (seriesLeads[proposal.series] ?? '') : '',
      suggested_rating: proposal.reject ? 1 : 0,
      final_rating: asset.rating ?? 0,
      final_pick: asset.pick ? 1 : asset.reject ? -1 : 0,
      engine_pick: proposal.role === 'best',
      quality_score: proposal.series
        ? 1 - (proposal.rank - 1) / Math.max(proposal.seriesSize - 1, 1)
        : 1,
    });
  }
  if (!items.length) return;
  // The gesture has already been saved; a log failure must not undo it.
  recordCullChoices(items).catch((error) => console.warn('cull choice log failed', error));
}

function classify(asset, proposal, decisions) {
  const override = decisions[asset.path];
  if (override === 'keep') return { bucket: 'keep', role: 'kept', overridden: true };
  if (override === 'drop') return { bucket: 'rejects', role: 'dropped', overridden: true };
  if (!proposal) return { bucket: 'keep', role: 'unscored', overridden: false };
  if (proposal.role === 'reject' || (!proposal.role && proposal.reject)) {
    return { bucket: 'rejects', role: 'reject', overridden: false };
  }
  if (proposal.role === 'uncertain') return { bucket: 'uncertain', role: 'uncertain', overridden: false };
  if (proposal.role === 'alternative') return { bucket: 'alternatives', role: 'alternative', overridden: false };
  return { bucket: 'keep', role: proposal.role === 'best' ? 'best' : 'single', overridden: false };
}

/// Computes verdict bins, burst list for inline A/B review, apply buckets,
/// and active visible entries for the Smart Cull grid.
export function cullView() {
  const {
    hits,
    proposals,
    decisions,
    tab,
    groupsOnly,
    includeUncertainInCut,
  } = cullAssist;

  const classified = hits.map((asset) => {
    const proposal = proposals[asset.path] || null;
    const info = classify(asset, proposal, decisions);
    return { asset, proposal, ...info };
  });

  // Group burst members ordered by engine rank (1 = best) while preserving the
  // shoot's natural burst order for Prev/Next stepping in Burst Review.
  const seriesMap = new Map();
  const seriesOrder = [];
  for (const entry of classified) {
    const series = entry.proposal?.series;
    if (!series) continue;
    if (!seriesMap.has(series)) {
      seriesMap.set(series, []);
      seriesOrder.push(series);
    }
    seriesMap.get(series).push(entry);
  }
  for (const members of seriesMap.values()) {
    members.sort((a, b) => (a.proposal?.rank ?? 999) - (b.proposal?.rank ?? 999));
  }

  let groupCount = 0;
  for (const entry of classified) {
    if ((entry.proposal?.subjects ?? 0) >= GROUP_SUBJECTS) groupCount += 1;
  }

  const bursts = [];
  for (const series of seriesOrder) {
    const members = seriesMap.get(series) || [];
    if (members.length > 1) bursts.push({ series, members });
  }

  const scoped = groupsOnly
    ? classified.filter((entry) => (entry.proposal?.subjects ?? 0) >= GROUP_SUBJECTS)
    : classified;

  const counts = {
    keep: 0,
    alternatives: 0,
    uncertain: 0,
    rejects: 0,
    all: scoped.length,
    groups: groupCount,
    bursts: bursts.length,
  };
  const keepEntries = [];
  const cutEntries = [];
  for (const entry of scoped) {
    counts[entry.bucket] += 1;
    if (entry.bucket === 'keep') keepEntries.push(entry);
    else if (
      entry.bucket === 'alternatives' ||
      entry.bucket === 'rejects' ||
      (includeUncertainInCut && entry.bucket === 'uncertain')
    ) {
      cutEntries.push(entry);
    }
  }

  const rawEntries = tab === 'all' ? scoped : scoped.filter((entry) => entry.bucket === tab);

  const entries = rawEntries.map((entry) => {
    const series = entry.proposal?.series;
    const members = series ? seriesMap.get(series) || [] : [];
    const burstTotal = members.length;
    const keptInBurst = members.filter((member) => member.bucket === 'keep').length;
    return {
      ...entry,
      burstSeries: burstTotal > 1 ? series : '',
      burstTotal,
      burstExtra: Math.max(0, burstTotal - keptInBurst),
      burstHasKeep: burstTotal > 1 && keptInBurst > 0,
    };
  });

  return {
    entries,
    bursts,
    counts,
    keepEntries,
    cutEntries,
    hasGroups: groupCount > 0,
    hasBursts: bursts.length > 0,
  };
}
