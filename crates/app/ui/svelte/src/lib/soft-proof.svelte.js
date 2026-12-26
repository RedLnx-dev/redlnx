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

// Soft proofing in Develop: the native preview shows the photo as a printer
// profile, or an output space, reproduces it. On or off lasts the session; the
// options are kept.

import { invoke } from '../../core/tauri.js';
import { showToast } from '../../shared/toast.js';
import { t } from './i18n.js';
import { createCopy } from './photo-variants.svelte.js';

/// The output spaces of the export, by their backend token.
export const PROOF_SPACES = [
  { id: 'srgb', name: 'sRGB' },
  { id: 'display-p3', name: 'Display P3' },
  { id: 'adobe-rgb', name: 'Adobe RGB' },
  { id: 'rec2020', name: 'Rec. 2020' },
  { id: 'prophoto', name: 'ProPhoto RGB' },
];

const STORAGE_KEY = 'redlnx.manualEdit.softProof.v1';
const isSpace = (id) => PROOF_SPACES.some((space) => space.id === id);

function normalize(value) {
  const space = PROOF_SPACES.find(({ id }) => id === value?.profile);
  const kept = !space && typeof value?.profile === 'string' && value.profile;
  const { id, name } = kept ? { id: value.profile, name: String(value.name || value.profile) } : (space ?? PROOF_SPACES[0]);
  return {
    profile: id,
    name,
    intent: value?.intent === 'perceptual' ? 'perceptual' : 'relative',
    paperWhite: value?.paperWhite === true,
    gamutWarning: value?.gamutWarning === true,
  };
}

function loadOptions() {
  try {
    return normalize(JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null'));
  } catch (_) {
    return normalize(null);
  }
}

/// `profiles` are the imported ones and the printer profiles the system holds,
/// listed when the panel opens. `share` is the part of the photo the gamut
/// warning marks, null while it is off. `imports` counts the changes to the
/// imported ones: a name can come back with another profile behind it.
export const softProof = $state({ on: false, pending: false, options: loadOptions(), profiles: [], share: null, imports: 0 });

/// A printer profile is proofed; an output space has one rendering and no paper.
export const proofsPrint = () => !isSpace(softProof.options.profile);

export const importedProfile = () =>
  softProof.profiles.find(({ id, installed }) => !installed && id === softProof.options.profile) ?? null;

export async function listProofProfiles() {
  try {
    softProof.profiles = await invoke('soft_proof_profiles');
  } catch (error) {
    showToast(String(error), 'error');
  }
}

function keep(patch) {
  softProof.options = normalize({ ...softProof.options, ...patch });
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(softProof.options));
  } catch (_) {}
}

/// Count again how much of the photo on screen the profile cannot make.
export function measureGamut() {
  return invoke('soft_proof_out_of_gamut').catch((error) => {
    console.warn('[soft-proof] gamut readout unavailable', error);
    return null;
  });
}

// One request at a time, each with the options as they stand when it leaves:
// the last one sent is the last choice.
let applied = Promise.resolve();
let revision = 0;
// The last options the preview took: a profile that cannot be proofed, or is
// no longer on disk, gives its place back to theirs.
let proven = normalize(null);

function apply() {
  const request = ++revision;
  softProof.pending = true;
  softProof.share = null;
  applied = applied
    .then(async () => {
      if (request !== revision) return;
      const proof = softProof.on ? $state.snapshot(softProof.options) : null;
      await invoke('set_soft_proof', { proof });
      if (proof) proven = proof;
    })
    .catch((error) => {
      if (request !== revision) return;
      showToast(String(error), 'error');
      if (softProof.options.profile === proven.profile) {
        softProof.on = false;
        return;
      }
      keep(proven);
      apply();
    })
    .finally(() => {
      if (request === revision) softProof.pending = false;
    });
}

export function setSoftProof(on) {
  if (softProof.on === on) return;
  softProof.on = on;
  apply();
}

export function changeSoftProof(patch) {
  keep(patch);
  if (softProof.on) apply();
}

export function chooseProofProfile(id) {
  const { name } = [...PROOF_SPACES, ...softProof.profiles].find((profile) => profile.id === id) ?? {};
  if (name) changeSoftProof({ profile: id, name });
}

const chooseFirst = ([first]) => chooseProofProfile(first.id);

export const isProfileFile = (path) => /\.ic[cm]$/i.test(path);

/// Import the profiles picked on disk; `choose` takes them.
export async function pickProofProfiles(choose = chooseFirst) {
  const picked = await window.__TAURI__?.dialog?.open?.({
    multiple: true,
    directory: false,
    // The GTK dialog matches a pattern to the letter.
    filters: [{ name: 'ICC', extensions: ['icc', 'icm', 'ICC', 'ICM'] }],
  });
  await importProofProfiles([picked].flat().filter(Boolean), choose);
}

/// Import `sourcePaths`; `choose` takes the profiles they gave.
export async function importProofProfiles(sourcePaths, choose = chooseFirst) {
  if (!sourcePaths.length) return;
  try {
    const outcomes = await invoke('soft_proof_import', { sourcePaths });
    softProof.imports += 1;
    const imported = outcomes.flatMap(({ Ok }) => (Ok ? [Ok] : []));
    for (const { Err } of outcomes) if (Err) showToast(Err, 'error');
    if (!imported.length) return;
    if (imported.length > 1) showToast(t('softProof.added', { count: imported.length }), 'success');
    await listProofProfiles();
    choose(imported);
  } catch (error) {
    showToast(String(error), 'error');
  }
}

export async function removeProofProfile() {
  const profile = importedProfile();
  if (!profile) return;
  try {
    await invoke('soft_proof_remove', { id: profile.id });
    softProof.imports += 1;
    chooseProofProfile(PROOF_SPACES[0].id);
    await listProofProfiles();
  } catch (error) {
    showToast(String(error), 'error');
  }
}

/// A copy of the photo to edit for this print, named after the profile.
export const createProofCopy = () => createCopy(softProof.options.name);
