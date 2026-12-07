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

function byManualOrder(a, b) {
  return a.sortIndex - b.sortIndex || a.label.localeCompare(b.label);
}

function rawAncestorIds(rows, parentId) {
  const index = new Map(rows.map((row) => [String(row.id), row]));
  const ids = [];
  const visited = new Set();
  let cursor = parentId ? index.get(String(parentId)) : null;
  while (cursor && !visited.has(String(cursor.id))) {
    const id = String(cursor.id);
    visited.add(id);
    ids.push(id);
    cursor = cursor.parent_id ? index.get(String(cursor.parent_id)) : null;
  }
  return ids;
}

export function projectCollectionMove(rows, collectionId, parentId) {
  const id = String(collectionId);
  const moved = rows.find((row) => String(row.id) === id);
  if (!moved || (parentId && rawAncestorIds(rows, parentId).includes(id))) return null;
  return rows.map((row) => ({
    ...row,
    parent_id: String(row.id) === id ? parentId || null : row.parent_id,
  }));
}

export function buildCollectionTree(rows) {
  const index = new Map();
  for (const row of rows) {
    index.set(row.id, {
      key: row.id,
      id: row.id,
      label: row.name,
      own: row.direct_count,
      count: 0,
      children: [],
      parentId: row.parent_id,
      trainInclude: Boolean(row.train_include),
      sortIndex: Number(row.sort_index ?? 0),
      pinned: Boolean(row.pinned),
      color: row.color ?? null,
      icon: row.icon ?? null,
      kind: row.kind || 'manual',
      query: row.query ?? null,
      queryError: row.query_error ?? null,
    });
  }
  const roots = [];
  for (const node of index.values()) {
    const parent = node.parentId ? index.get(node.parentId) : null;
    if (parent) parent.children.push(node);
    else roots.push(node);
  }
  // A smart child's results are not photos of its set: the set's grid (the
  // collection subtree) never shows them, so its count does not either.
  const total = (node) => {
    node.count = node.own;
    for (const child of node.children) {
      const count = total(child);
      if (child.kind !== 'smart') node.count += count;
    }
    node.children.sort(byManualOrder);
    return node.count;
  };
  roots.forEach(total);
  roots.sort(byManualOrder);
  return roots;
}

export function findCollection(nodes, id) {
  for (const node of nodes) {
    if (node.id === id) return node;
    const hit = findCollection(node.children, id);
    if (hit) return hit;
  }
  return null;
}

export function subtreeIds(node) {
  const ids = [];
  const pending = [node];
  while (pending.length) {
    const current = pending.shift();
    if (!current) continue;
    ids.push(current.id);
    pending.unshift(...(current.children || []));
  }
  return ids;
}

export function openPathTo(roots, id) {
  const keys = [];
  const visited = new Set();
  let cursor = findCollection(roots, id);
  while (cursor && !visited.has(cursor.id)) {
    visited.add(cursor.id);
    keys.unshift(cursor.key);
    cursor = cursor.parentId ? findCollection(roots, cursor.parentId) : null;
  }
  return keys;
}

/// Root-to-leaf labels of one collection: the trail a photo's collection line
/// shows, so a nested album is not four identical-looking names in a row.
export function collectionTrail(roots, id) {
  const labels = [];
  const visited = new Set();
  let cursor = findCollection(roots, id);
  while (cursor && !visited.has(cursor.id)) {
    visited.add(cursor.id);
    labels.unshift(cursor.label);
    cursor = cursor.parentId ? findCollection(roots, cursor.parentId) : null;
  }
  return labels;
}

export function pinnedCollections(roots) {
  const pinned = [];
  const walk = (nodes) => {
    for (const node of nodes) {
      if (node.pinned) pinned.push({ ...node, children: [] });
      walk(node.children);
    }
  };
  walk(roots);
  return pinned.sort(byManualOrder);
}

export function siblingsOf(roots, node) {
  if (!node.parentId) return roots;
  return findCollection(roots, node.parentId)?.children ?? [];
}

export function orderAfterDrop(siblings, draggedKey, overKey, edge) {
  const keys = siblings.map((sibling) => sibling.key).filter((key) => key !== draggedKey);
  const at = keys.indexOf(overKey);
  if (at < 0) return null;
  keys.splice(edge === 'after' ? at + 1 : at, 0, draggedKey);
  return keys;
}
