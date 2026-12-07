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

//! Training progress feature: pure batch/filter/name/genre helpers (no DOM,
//! no app `state`, no module-level mutable state).

export function makeTrainingPackId(packName) {
  if (globalThis.crypto?.randomUUID) {
    return `pack-${globalThis.crypto.randomUUID()}`;
  }
  const slug = String(packName || 'pack')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '')
    .slice(0, 48) || 'pack';
  return `pack-${slug}-${Date.now().toString(36)}`;
}

export function uniqueSubstyleName(name, usedNames) {
  let candidate = name;
  let suffix = 2;
  while (usedNames.has(candidate.toLowerCase())) {
    candidate = `${name} ${suffix}`;
    suffix += 1;
  }
  usedNames.add(candidate.toLowerCase());
  return candidate;
}

export function genreIdFromSuggestion(batch) {
  const raw = String(batch?.suggested_genre || batch?.label || '').toLowerCase();
  if (raw.includes('concert') || raw.includes('music')) return 'concert';
  if (raw.includes('wedding')) return 'wedding';
  if (raw.includes('landscape') || raw.includes('travel')) return 'landscape';
  if (raw.includes('street') || raw.includes('documentary')) return 'street';
  if (raw.includes('portrait')) return 'portrait';
  if (raw.includes('event') || raw.includes('corporate')) return 'event';
  if (raw.includes('sports')) return 'sports';
  if (raw.includes('wildlife')) return 'wildlife';
  if (raw.includes('macro') || raw.includes('product')) return 'macro';
  if (raw.includes('food')) return 'food';
  if (raw.includes('architecture') || raw.includes('interior')) return 'architecture';
  if (raw.includes('astro') || raw.includes('night')) return 'astro';
  return null;
}

// A Library collection IS a flagged source: the backend resolves its members
// from the catalog by sourceId.
export function packCollectionsFromBatches({ batches, plannedNames }) {
  return batches.map((batch, index) => ({
    sourceId: String(batch?.id || `collection-${index + 1}`),
    name: plannedNames[index] || batch?.recommended_style_name || batch?.label || `Collection ${index + 1}`,
    genre: genreIdFromSuggestion(batch)
  }));
}

export function progressUpdateFromSnapshot(snapshot) {
  const stageTotal = Number(snapshot?.stage_total || 0);
  const stageProcessed = Number(snapshot?.stage_processed || 0);
  const percentage = Number.isFinite(snapshot?.stage_percentage) && snapshot.stage_percentage !== null
    ? snapshot.stage_percentage
    : null;
  return {
    total: stageTotal,
    processed: stageProcessed,
    successful: stageProcessed,
    failed: 0,
    phase: snapshot?.phase || 'fast',
    step: snapshot?.step || null,
    step_elapsed_seconds: 0,
    current_file: snapshot?.current_file || null,
    current_raw_path: snapshot?.current_raw_path || null,
    percentage,
    adjustment_preview: snapshot?.adjustment_preview || null,
    deep_processed: Number(snapshot?.deep_processed || 0),
    deep_total: Number(snapshot?.deep_total || 0),
    deep_cached: Number(snapshot?.deep_cached || 0),
    deep_selected: Number(snapshot?.deep_selected || 0),
    deep_planned: Number(snapshot?.deep_planned || 0),
    deep_status: null
  };
}

export function packStylesFromResult(result) {
  if (!result) return [];
  const entry = (outcome, extra) => ({
    id: outcome?.result?.style_id,
    name: outcome?.result?.style_name,
    candidates: (outcome?.result?.suggested_preview_candidates || []).map((c) => c.raw_path).filter(Boolean),
    ...extra
  });
  const styles = [entry(result.signature, { signature: true })];
  (result.substyles || []).forEach((outcome) => {
    styles.push(entry(outcome, { source: outcome?.source_id || '' }));
  });
  return styles.filter((style) => style.id);
}
