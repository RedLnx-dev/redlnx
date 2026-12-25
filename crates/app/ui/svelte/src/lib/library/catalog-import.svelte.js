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

// Catalog ingest (.lrcat) state, shared because the trigger sits in the
// library settings menu (unmounted on close) while the setup/sync dialogs live
// in LibraryPage, so a running import survives the menu. A finished import
// bumps the library data revision, which the views reload from.
import {
  libraryStatus,
  libraryCatalogSources,
  libraryInspectLrcat,
  libraryImportMany,
  libraryImportLrcatScoped,
  onCatalogImportProgress,
  selectCatalogFile,
  showToast,
  t,
} from '../library-bridge.js';
import { bumpLibraryData } from './library-filter.svelte.js';
import { workspaceFromSource } from './library-workspace.svelte.js';

export const catalogImport = $state({
  // { stage } while reading, { phase, done, total, currentLabel } while
  // importing a batch, { error } on failure, null when idle.
  progress: null,
  readingLabel: '',
  report: null,
  manifest: null,
  syncSource: null,
  sources: [],
});

let inspectToken = 0;

// A catalog Lightroom Classic holds open is refused with this marker.
export function catalogImportError(error) {
  const text = String(error);
  return text.includes('LRCAT_OPEN_IN_LIGHTROOM') ? t('catalog.lrcatOpenInLightroom') : text;
}

export async function refreshCatalogSources() {
  try {
    const status = await libraryStatus();
    catalogImport.sources = status?.store_exists ? (await libraryCatalogSources()) || [] : [];
  } catch {
    catalogImport.sources = [];
  }
}

export async function importCatalogPaths(paths) {
  catalogImport.progress = null;
  catalogImport.report = null;
  // A single catalog goes through the scoped setup dialog; several at once are
  // imported wholesale with progress.
  if (paths.length === 1) {
    await openCatalogSetup(paths[0]);
    return;
  }
  const unlisten = await onCatalogImportProgress((progress) => {
    catalogImport.progress = progress;
  });
  try {
    catalogImport.report = await libraryImportMany(paths);
    catalogImport.progress = null;
    bumpLibraryData();
  } catch (error) {
    catalogImport.progress = { error: catalogImportError(error) };
  } finally {
    (await unlisten)?.();
  }
}

export async function openCatalogSetup(path) {
  const token = ++inspectToken;
  const label = String(path || '').split(/[\\/]/).pop() || '';
  catalogImport.manifest = null;
  catalogImport.readingLabel = label;
  catalogImport.progress = { stage: 'read' };
  try {
    const manifest = await libraryInspectLrcat(path);
    if (token !== inspectToken) return;
    catalogImport.manifest = manifest;
    catalogImport.readingLabel = '';
    catalogImport.progress = null;
  } catch (error) {
    if (token !== inspectToken) return;
    catalogImport.readingLabel = '';
    catalogImport.progress = { error: catalogImportError(error) };
  }
}

export async function pickLrcatCatalogImport() {
  const path = await selectCatalogFile().catch(() => null);
  if (!path) return;
  await openCatalogSetup(path);
  if (catalogImport.progress?.error) showToast(catalogImport.progress.error, 'error');
}

// `asWorkspace`: the catalog lands in a workspace of its own instead of only
// merging into the whole catalog.
export async function runScopedCatalogImport({ asWorkspace = false, ...options }) {
  const manifest = catalogImport.manifest;
  if (!manifest) return;
  catalogImport.progress = { stage: 'read' };
  // The backend reports each stage (read, map, insert, history) as it starts.
  const unlisten = onCatalogImportProgress((progress) => {
    if (catalogImport.progress && !catalogImport.progress.error && progress?.phase) {
      catalogImport.progress = { stage: progress.phase };
    }
  });
  try {
    const report = await libraryImportLrcatScoped({ path: manifest.path, ...options });
    catalogImport.report = { succeeded: 1, failed: 0, catalogs: [{ report }] };
    if (catalogImport.manifest === manifest) catalogImport.manifest = null;
    catalogImport.progress = null;
    bumpLibraryData();
    if (asWorkspace && report?.source_id) await workspaceFromSource(report.source_id);
  } catch (error) {
    const message = catalogImportError(error);
    catalogImport.progress = { error: message };
    // The dialog, closed while the import ran, cannot say how it ended.
    if (catalogImport.manifest !== manifest) showToast(message, 'error');
  } finally {
    (await unlisten.catch(() => null))?.();
  }
}

export function closeCatalogSetup() {
  inspectToken += 1;
  catalogImport.manifest = null;
  // Only the reading of a catalog stops here: an import goes on with its progress.
  if (catalogImport.readingLabel) catalogImport.progress = null;
  catalogImport.readingLabel = '';
}

export function openCatalogSync(source) {
  catalogImport.syncSource = source;
}

export function closeCatalogSync() {
  catalogImport.syncSource = null;
}

export function catalogConflictCount(report) {
  return (report?.catalogs || []).reduce(
    (total, item) => total + Number(item.report?.conflicts || 0),
    0,
  );
}
