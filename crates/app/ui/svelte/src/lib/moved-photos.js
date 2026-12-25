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

// Photos whose files took another path: a rename, a move, or the undo of
// either. Everything that holds a photo by its path outside the catalog (the
// editor, the strip, a selection) follows from here.

const PHOTOS_MOVED = 'redlnx:photos-moved';

const PHOTO_KINDS = new Set(['fileops-rename', 'fileops-move', 'fileops-resumed', 'fileops-undone']);

// The catalog writes a Windows path with `/`, a file operation reports it with
// the separators of the system. A `\` is part of a name everywhere else.
const catalogPath = (path) => (/^(?:[A-Za-z]:|[\\/]{2})/.test(path) ? path.replace(/\\/g, '/') : path);

/// What a finished file operation did to the paths, from its library mutation:
/// `(path) => the path now, or null when it did not change`. Null when the
/// mutation moved no photo.
export function movedPaths(payload) {
  const { kind, assetIds = [], paths = [] } = payload ?? {};
  // One source and one target per photo, in that order.
  if (!PHOTO_KINDS.has(kind) || !assetIds.length || paths.length !== assetIds.length * 2) return null;
  const undone = kind === 'fileops-undone';
  const moved = new Map();
  for (let at = 0; at < paths.length; at += 2) {
    const [source, target] = [catalogPath(paths[at]), catalogPath(paths[at + 1])];
    if (undone) moved.set(target, source);
    else moved.set(source, target);
  }
  return (path) => moved.get(catalogPath(String(path ?? ''))) ?? null;
}

export function announceMovedPhotos(payload) {
  const pathNow = movedPaths(payload);
  if (pathNow) window.dispatchEvent(new CustomEvent(PHOTOS_MOVED, { detail: { pathNow } }));
}

/// Runs `follow(pathNow)` for every operation that moved photos.
export function onPhotosMoved(follow) {
  const run = (event) => follow(event.detail.pathNow);
  window.addEventListener(PHOTOS_MOVED, run);
  return () => window.removeEventListener(PHOTOS_MOVED, run);
}

/// The rows of `items` at the paths they have now; the same list when none
/// moved.
export function atPathsNow(items, pathNow) {
  let changed = false;
  const next = items.map((item) => {
    const path = pathNow(item?.path);
    if (!path) return item;
    changed = true;
    return { ...item, path };
  });
  return changed ? next : items;
}
