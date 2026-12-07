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

// Query identity deliberately excludes UI revisions: returning to a view reuses its loaded blocks.
// A smart collection whose saved query has text runs as that saved query: it
// ranks by meaning, so it has no timeline (a relational one does, server-side).
export function browserContext(kind, scopeKey, filter, facets, sort, includeNested = false, semanticScope = false) {
  const scoped = { ...(facets || {}) };
  if (scopeKey && kind === 'person') {
    scoped.person_id = scopeKey;
  } else if (scopeKey && kind !== 'grid') {
    if (kind === 'folder') {
      delete scoped.folder;
      delete scoped.folder_exact;
    } else {
      delete scoped.collection_id;
      delete scoped.collection_exact;
    }
    scoped[kind === 'folder' ? (includeNested ? 'folder' : 'folder_exact') : (includeNested ? 'collection_id' : 'collection_exact')] = scopeKey;
  }
  const text = filter.text.trim();
  const smartId = semanticScope && scopeKey ? scopeKey
    : !scopeKey && filter.kind === 'smart' ? filter.smartId : null;
  const query = kind === 'grid' || Boolean(scopeKey || text || smartId || Object.keys(scoped).length);
  const timeline = !text && !smartId && !scoped.missing && (!sort || sort.key === 'date');
  const context = {
    query, timeline, text, smartId, sort,
    facets: Object.keys(scoped).length ? Object.fromEntries(Object.entries(scoped).sort(([a], [b]) => a.localeCompare(b))) : null,
    direction: sort?.dir || 'desc',
    granularity: kind === 'grid' ? 'month' : 'day',
  };
  return { ...context, key: JSON.stringify(context) };
}

export function timelineRailLabels(buckets) {
  const years = new Set(buckets.filter((item) => /^\d{4}/.test(item.ym)).map((item) => item.ym.slice(0, 4)));
  return buckets.map(({ ym }) => {
    if (!/^\d{4}/.test(ym)) return null;
    if (years.size > 1) return ym.slice(0, 4);
    if (ym.length === 13) return `${ym.slice(11)}:00`;
    if (ym.length === 10) return ym.slice(5);
    return ym.slice(0, 4);
  });
}

export function nextSearchPage(parsed, assets, limit, pageSize) {
  const offsetPage = !parsed?.residual_text?.trim();
  return {
    limit: offsetPage ? pageSize : limit + pageSize,
    offset: offsetPage ? new Set(assets.map((asset) => String(asset.asset_id))).size : null,
    offsetPage,
  };
}
