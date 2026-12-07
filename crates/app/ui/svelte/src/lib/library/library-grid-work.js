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

export const TIMELINE_SETTLE_MS = 120;
export const TIMELINE_SECTION_LIMIT = 8;
export const TIMELINE_MARGIN_ABOVE = 1200;
export const TIMELINE_MARGIN_BELOW = 2000;

// Justified rows have monotone top and bottom edges, including the last row.
export function visiblePositionIndices(positions, top, bottom) {
  let low = 0;
  let high = positions.length;
  while (low < high) {
    const middle = Math.floor((low + high) / 2);
    const position = positions[middle];
    if (position.top + position.height < top) low = middle + 1;
    else high = middle;
  }
  const visible = [];
  for (let index = low; index < positions.length && positions[index].top <= bottom; index += 1) {
    visible.push(index);
  }
  return visible;
}

const centerDistance = (item, center) => Math.abs((item.top + item.bottom) / 2 - center);

export function selectTimelineSections(items, viewportTop, viewportBottom) {
  const center = (viewportTop + viewportBottom) / 2;
  const visible = items
    .filter((item) => item.bottom >= viewportTop && item.top <= viewportBottom)
    .sort((a, b) => centerDistance(a, center) - centerDistance(b, center));
  const below = items
    .filter(
      (item) =>
        item.top > viewportBottom && item.top <= viewportBottom + TIMELINE_MARGIN_BELOW,
    )
    .sort((a, b) => a.top - b.top);
  const above = items
    .filter(
      (item) => item.bottom < viewportTop && item.bottom >= viewportTop - TIMELINE_MARGIN_ABOVE,
    )
    .sort((a, b) => b.bottom - a.bottom);
  const marginCapacity = Math.max(0, TIMELINE_SECTION_LIMIT - visible.length);
  return visible.concat(below, above).slice(0, visible.length + marginCapacity);
}

export function mergeBucketSections(sections, buckets, release, forceStale = new Set()) {
  const held = new Map(sections.map((section) => [section.ym, section]));
  const stale = new Set();
  const merged = buckets.map((bucket) => {
    const section = held.get(bucket.year_month);
    held.delete(bucket.year_month);
    if (!section) {
      return {
        ym: bucket.year_month,
        count: bucket.count,
        assets: null,
        manager: null,
        loading: false,
        bodyEl: null,
        heightCache: null,
      };
    }
    const forced = forceStale === true ? Boolean(section.assets) : forceStale.has(bucket.year_month);
    if (section.count === bucket.count && !forced) return section;
    stale.add(bucket.year_month);
    if (section.count === bucket.count) return section;
    return { ...section, count: bucket.count, heightCache: null };
  });
  for (const section of held.values()) release(section);
  return { sections: merged, stale };
}

export async function loadBucketPages({ yearMonth, pageSize, fetchPage, isCurrent }) {
  const cards = [];
  let cursor = null;
  const seenCursors = new Set();
  do {
    if (!isCurrent()) return null;
    const page = await fetchPage(yearMonth, cursor, pageSize);
    if (!isCurrent()) return null;
    const pageCards = Array.isArray(page?.cards) ? page.cards : [];
    for (const card of pageCards) cards.push(card);
    const nextCursor = page?.next_cursor ?? null;
    if (!nextCursor) return cards;
    const cursorKey = JSON.stringify(nextCursor);
    if (pageCards.length === 0 || seenCursors.has(cursorKey)) {
      throw new Error(`Invalid bucket cursor progression for ${yearMonth}`);
    }
    seenCursors.add(cursorKey);
    cursor = nextCursor;
  } while (cursor);
  return cards;
}

export function reflectGradingLists(sections, searchResults, viewerItems, updated, gradingOf) {
  const byId = new Map(
    updated.map((asset) => [String(asset.variant_id || asset.asset_id), asset]),
  );
  const mergeList = (assets) => {
    let changed = false;
    const next = assets.map((asset) => {
      const graded = byId.get(String(asset.variant_id || asset.asset_id));
      if (!graded) return asset;
      const fields = gradingOf(graded);
      if (
        fields.rating === asset.rating &&
        fields.pick === asset.pick &&
        fields.reject === asset.reject &&
        fields.color_label === asset.color_label
      ) {
        return asset;
      }
      changed = true;
      return { ...asset, ...fields };
    });
    return changed ? next : assets;
  };
  let sectionsChanged = false;
  const nextSections = sections.map((section) => {
    if (!section.assets) return section;
    const assets = mergeList(section.assets);
    if (assets === section.assets) return section;
    sectionsChanged = true;
    return { ...section, assets };
  });
  return {
    sections: sectionsChanged ? nextSections : sections,
    searchResults: searchResults ? mergeList(searchResults) : searchResults,
    viewerItems: mergeList(viewerItems),
  };
}
