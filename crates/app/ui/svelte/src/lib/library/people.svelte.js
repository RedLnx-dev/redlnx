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

import { invoke, reloadLibraryFaceCrop } from '../library-bridge.js';
import { faceCrops } from './face-crops.svelte.js';
import { activeWorkspace } from './library-workspace.svelte.js';

const SORT_KEY = 'redlnx.library.people.sort';
export const PEOPLE_SORT_OPTIONS = [
  { value: 'events:desc', label: 'people.sortEventsDesc' },
  { value: 'photos:desc', label: 'people.sortPhotosDesc' },
  { value: 'name:asc', label: 'catalog.sortNameAsc' },
];

function readSort() {
  try {
    const stored = localStorage.getItem(SORT_KEY);
    if (PEOPLE_SORT_OPTIONS.some((option) => option.value === stored)) return stored;
  } catch {
    // No storage: the default order.
  }
  return PEOPLE_SORT_OPTIONS[0].value;
}

// `revision` moves when a correction changes who is who, so the lists
// reload; `faces` shows a person's faces in place of the photos; `sort` is
// the order of the people's list.
export const people = $state({ revision: 0, faces: false, sort: readSort() });

export function setPeopleSort(value) {
  people.sort = value;
  try {
    localStorage.setItem(SORT_KEY, value);
  } catch {
    // The order holds for this session.
  }
}

export const peopleList = (scope) => invoke('library_people_list', { scope });
export const personFaces = (personId, scope) => invoke('library_people_faces', { personId, scope });
export const photoFaces = (assetId) => invoke('library_people_photo_faces', { assetId });
export const findPeople = (scope) => invoke('library_faces_embed_start', scope || {});
export const findPeopleProgress = (scope) => invoke('library_faces_embed_progress', scope || {});
export const pauseFindPeople = () => invoke('library_faces_embed_pause');
// The latest faces of the running pass: 32 x 32 RGB each, end to end.
export const recentFaces = async () => new Uint8Array(await invoke('library_faces_recent'));
export const renamePerson = (personId, name) => invoke('library_people_rename', { personId, name });
export const hidePerson = (personId, hidden) => invoke('library_people_hide', { personId, hidden });
export const mergePeople = (into, from) => invoke('library_people_merge', { into, from });
export const keepApart = (personId, otherPersonId) => invoke('library_people_keep_apart', { personId, otherPersonId });
export const undoMerge = (mergeId) => invoke('library_people_undo_merge', { mergeId });
export const rejectFaces = (detectionIds) => invoke('library_people_reject_faces', { detectionIds });
export const notFaces = (detectionIds) => invoke('library_people_not_faces', { detectionIds });
export const forgetPerson = (personId) => invoke('library_people_forget', { personId });
export const regroupPeople = () => invoke('library_people_regroup');
export const groupingProgress = () => invoke('library_people_grouping_progress');
export const similarPeople = (personId) => invoke('library_people_similar', { personId });
export const assignFaces = (detectionIds, personId) => invoke('library_people_assign_faces', { detectionIds, personId });
export const setPersonCover = (personId, detectionId) => invoke('library_people_set_cover', { personId, detectionId });

// Show the person by this face. Its crop was cut again, sharp: the one on
// screen follows.
export async function chooseCover(personId, detectionId) {
  await setPersonCover(personId, detectionId);
  await reloadLibraryFaceCrop(detectionId).catch(() => null);
  faceCrops.revision += 1;
}
export const eventSpan = (assetId) => invoke('library_people_event_span', { assetId });

// Face vectors a recognizer other than the installed one left behind: the
// catalog panel and the AI models settings both show `found` and remove them.
export const staleFaces = $state({ found: null });

export async function staleFaceVectors() {
  staleFaces.found = await invoke('library_faces_stale').catch(() => null);
}

export async function dropStaleFaceVectors() {
  staleFaces.found = await invoke('library_faces_drop_stale');
}

export function peopleChanged() {
  people.revision += 1;
}

// The people view's scope: the active workspace, else the whole catalog.
export function workspaceScope() {
  const workspace = activeWorkspace();
  if (!workspace?.folders?.length && !workspace?.collections?.length) return null;
  return { folders: workspace.folders ?? [], collections: workspace.collections ?? [] };
}
