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

import { timestampOf } from './browse-filter.js';

function newestStamp(left, right) {
  const a = timestampOf(left);
  const b = timestampOf(right);
  if (a == null) return b == null ? null : right;
  if (b == null) return left;
  return b > a ? right : left;
}

function segmentsOf(dir) {
  const segments = [];
  let prefix = '';
  let current = '';
  for (const token of dir.split(/([\\/])/)) {
    if (token === '/' || token === '\\') {
      if (current) {
        segments.push({ label: current, path: prefix + current });
        prefix = prefix + current + token;
        current = '';
      } else {
        prefix += token;
      }
    } else {
      current = token;
    }
  }
  if (current) segments.push({ label: current, path: prefix + current });
  return segments;
}

function normalizedPath(path) {
  return String(path || '')
    .replace(/[\\/]+/g, '/')
    .replace(/\/$/, '');
}

function comparablePath(path) {
  const value = normalizedPath(path);
  return /^[a-z]:\//i.test(value) || String(path).includes('\\')
    ? value.toLocaleLowerCase()
    : value;
}

function samePath(left, right) {
  return comparablePath(left) === comparablePath(right);
}

export function isFolderDescendant(path, ancestor) {
  const child = comparablePath(path);
  const parent = comparablePath(ancestor);
  return Boolean(parent && child !== parent && child.startsWith(`${parent}/`));
}

function cloneNodes(nodes) {
  return nodes.map((node) => ({ ...node, children: cloneNodes(node.children || []) }));
}

function takeNode(nodes, path) {
  const index = nodes.findIndex((node) => samePath(node.path, path));
  if (index >= 0) return nodes.splice(index, 1)[0];
  for (const node of nodes) {
    const found = takeNode(node.children || [], path);
    if (found) return found;
  }
  return null;
}

function findNode(nodes, path) {
  for (const node of nodes) {
    if (samePath(node.path, path)) return node;
    const found = findNode(node.children || [], path);
    if (found) return found;
  }
  return null;
}

function parentPath(path) {
  const value = normalizedPath(path);
  const index = value.lastIndexOf('/');
  return index < 0 ? '' : value.slice(0, index) || '/';
}

function rewriteSubtreePath(node, from, destination) {
  const path = projectMovedFolderPath(node.path, from, destination);
  node.path = path;
  node.key = path;
  for (const child of node.children || []) rewriteSubtreePath(child, from, destination);
}

export function projectMovedFolderPath(path, from, destination) {
  if (!samePath(path, from) && !isFolderDescendant(path, from)) return path;
  const sourceParts = normalizedPath(from).split('/');
  const nodeParts = normalizedPath(path).split('/');
  const suffix = nodeParts.slice(sourceParts.length);
  const separator = String(destination).includes('\\') ? '\\' : '/';
  return [String(destination).replace(/[\\/]+$/, ''), ...suffix].join(separator);
}

function recalculateCounts(nodes) {
  for (const node of nodes) {
    recalculateCounts(node.children || []);
    node.count = Number(node.own || 0) + node.children.reduce((sum, child) => sum + child.count, 0);
    node.lastImportTs = node.children.reduce(
      (stamp, child) => newestStamp(stamp, child.lastImportTs),
      node.ownLastImportTs,
    );
    node.children.sort((left, right) => left.label.localeCompare(right.label));
  }
  nodes.sort((left, right) => left.label.localeCompare(right.label));
}

export function moveFolderSubtree(nodes, from, destination) {
  if (
    !from ||
    !destination ||
    samePath(from, destination) ||
    isFolderDescendant(destination, from)
  ) {
    return null;
  }
  const projected = cloneNodes(nodes || []);
  if (findNode(projected, destination)) return null;
  const moved = takeNode(projected, from);
  if (!moved) return null;
  const parent = findNode(projected, parentPath(destination));
  if (!parent) return null;
  rewriteSubtreePath(moved, from, destination);
  parent.children.push(moved);
  recalculateCounts(projected);
  return projected;
}

export function hasFolder(nodes, path) {
  return Boolean(findNode(nodes || [], path));
}

export function addEmptyFolder(nodes, path) {
  if (!path || findNode(nodes || [], path)) return nodes;
  const projected = cloneNodes(nodes || []);
  const parent = findNode(projected, parentPath(path));
  if (!parent) return nodes;
  const label = normalizedPath(path).split('/').at(-1);
  parent.children.push({
    key: path,
    label,
    path,
    own: 0,
    count: 0,
    ownLastImportTs: null,
    lastImportTs: null,
    children: [],
  });
  recalculateCounts(projected);
  return projected;
}

export function buildFolderTree(rows, locations = []) {
  const roots = [];
  const index = new Map();
  for (const row of rows) {
    let siblings = roots;
    let node = null;
    const mount = locations.filter((root) => samePath(row.dir, root.path) || isFolderDescendant(row.dir, root.path))
      .sort((a, b) => b.path.length - a.path.length)[0];
    const segments = segmentsOf(row.dir);
    const visible = mount
      ? [{ path: mount.path, label: mount.name }, ...segments.filter((segment) => isFolderDescendant(segment.path, mount.path))]
      : segments;
    for (const segment of visible) {
      node = index.get(segment.path);
      if (!node) {
        node = {
          key: segment.path,
          label: segment.label,
          path: segment.path,
          own: 0,
          count: 0,
          ownLastImportTs: null,
          lastImportTs: null,
          children: [],
        };
        index.set(segment.path, node);
        siblings.push(node);
      }
      siblings = node.children;
    }
    if (node) {
      node.own += row.count;
      node.ownLastImportTs = newestStamp(node.ownLastImportTs, row.last_import_ts);
      node.lastImportTs = node.ownLastImportTs;
      if (row.train_include) node.trainInclude = true;
    }
  }
  const total = (node) => {
    node.count = node.own + node.children.reduce((sum, child) => sum + total(child), 0);
    for (const child of node.children) {
      node.lastImportTs = newestStamp(node.lastImportTs, child.lastImportTs);
    }
    node.children.sort((a, b) => a.label.localeCompare(b.label));
    return node.count;
  };
  roots.forEach(total);
  roots.sort((a, b) => a.label.localeCompare(b.label));
  return roots;
}

export function filterFlat(nodes, query, cap) {
  const needle = String(query || '')
    .trim()
    .toLowerCase();
  const result = { matches: [], overflow: 0 };
  if (!needle) return result;
  const stack = [...nodes];
  while (stack.length) {
    const node = stack.pop();
    if (node.label.toLowerCase().includes(needle)) {
      if (result.matches.length < cap) result.matches.push(node);
      else result.overflow += 1;
    }
    if (node.children?.length) stack.push(...node.children);
  }
  result.matches.sort((a, b) => a.label.localeCompare(b.label));
  return result;
}
