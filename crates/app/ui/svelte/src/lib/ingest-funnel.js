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

const PRIORITY = ['running', 'attention', 'user-paused', 'auto-park', 'waiting-idle', 'manual', 'off', 'complete', 'unavailable'];
const policyMode = (policy) => (!policy?.enabled ? 'off' : policy.schedule === 'idle' ? 'idle' : 'manual');

function policyFor(key, policies) {
  return policies.find((item) => item.stage === key || item.stage.startsWith(`${key}:`));
}

function rowState(row, policy, governor, unavailable) {
  if (unavailable || row.fetchError) return 'unavailable';
  if (row.jobError || (row.def.key === 'embedding' && row.indexState === 'invalid')) return 'attention';
  const progress = row.progress;
  const pending = Number(progress?.pending) || 0;
  const failed = Number(progress?.failed) || 0;
  const total = Number(progress?.total) || 0;
  const done = Number(progress?.done) || 0;
  const mode = policy ? policyMode(policy) : 'manual';
  if (row.running) return 'running';
  if (policy?.userPaused) return 'user-paused';
  if (failed > 0) return 'attention';
  if (mode === 'off') return 'off';
  if (pending > 0 && mode === 'idle') {
    return governor?.activity === 'active' ? 'auto-park' : 'waiting-idle';
  }
  if (pending > 0) return 'manual';
  if (total > 0 && done >= total) return 'complete';
  return 'unavailable';
}

function projectRow(row, policies, governor, unavailable) {
  const policy = policyFor(row.def.key, policies);
  const progress = row.progress;
  const reasons = Array.isArray(progress?.failure_reasons)
    ? progress.failure_reasons.filter((item) => item?.reason)
    : [];
  const retry = row.retry || {};
  const active = Boolean(row.running || Number(progress?.total) || Number(progress?.pending) || Number(progress?.failed) || !row.def.transient);
  return {
    ...row,
    policy,
    state: rowState(row, policy, governor, unavailable),
    reasons,
    reasonUnavailable: Number(progress?.failed) > 0 && reasons.length === 0,
    hasRetry: Boolean(retry.retrying || retry.failed_permanent || retry.failed_exhausted),
    active,
  };
}

export function buildIngestFunnel({ defs, rows, policies = [], governor = null, initialized = false, refreshError = '' }) {
  const byKey = new Map(rows.map((row) => [row.def.key, row]));
  const phases = new Map();
  const unavailable = !initialized || (!governor && Boolean(refreshError));
  for (const def of defs) {
    const row = projectRow(byKey.get(def.key) || { def, progress: null, retry: null, running: false }, policies, governor, unavailable);
    const key = def.phaseKey || def.key;
    if (!phases.has(key)) {
      phases.set(key, { key, labelKey: def.phaseLabelKey || def.labelKey, rows: [] });
    }
    phases.get(key).rows.push(row);
  }
  return [...phases.values()].map((phase) => {
    const visibleRows = phase.rows.filter((row) => row.active);
    const stateRows = visibleRows.length ? visibleRows : phase.rows;
    return {
      ...phase,
      rows: visibleRows,
      state:
        PRIORITY.find((state) => stateRows.some((row) => row.state === state)) || 'unavailable',
    };
  });
}
