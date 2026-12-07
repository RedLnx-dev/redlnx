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

import { invoke, listen } from '../../core/tauri.js';
import { t } from './i18n.js';
import { jobsStore } from './jobs-store.svelte.js';

// Reopens the engine compilation dialog after "continue in background".
export const OPEN_ENGINE_COMPILE_EVENT = 'redlnx:open-engine-compile';

// The compilation runs in the backend whether this window listened or not: a
// pass that began before the window was up, or an event lost while listeners
// are replaced, comes from the state the backend holds. `seq` orders the two
// sources: an answer older than the last state is dropped, and the latest one
// is put back if an older event overwrote it.
export function watchEngineCompile(intervalMs = 3000) {
  if (typeof invoke !== 'function') return () => {};
  let seen = -1;
  let timer = 0;
  const apply = (state) => {
    if (!state || !(state.seq >= seen)) return;
    const shown = state.finished ? null : state.seq;
    if (state.seq === seen && (jobsStore.engineCompile?.seq ?? null) === shown) return;
    seen = state.seq;
    jobsStore.engineCompile = state.finished ? null : state;
  };
  const sync = async () => {
    try {
      apply(await invoke('get_engine_compile_status'));
    } catch (_) {
      clearInterval(timer);
    }
  };
  const pending = listen?.('engine-compile-progress', (event) => apply(event?.payload))?.catch(() => null);
  void sync();
  timer = setInterval(sync, intervalMs);
  return () => {
    clearInterval(timer);
    void pending?.then((off) => off?.());
  };
}

// The session consumer a compiled graph serves, as the feature the user knows.
const FEATURE_BY_CONSUMER = {
  'sensor-denoise': 'denoise',
  ai_denoise: 'denoise',
  ai_denoise_bayer: 'denoise',
  mask_birefnet: 'subject',
  mask_matting: 'hair',
  mask_matting_light: 'hair',
  mask_edge_matte: 'hair',
  mask_sky: 'sky',
  mask_zim_encoder: 'click',
  mask_zim_decoder: 'click',
  mask_efficient_sam: 'click',
  mask_face_detect: 'faces',
  mask_face_parts: 'faceParts',
  mask_depth_anything: 'depth',
  clip_visual: 'search',
  clip_textual: 'search',
  scene_classifier: 'scene',
  geocalib: 'upright',
};

export function compileModelLabel(consumer) {
  return t(`jobs.engineCompile.models.${FEATURE_BY_CONSUMER[consumer] || 'other'}`);
}

export function compileElapsedLabel(seconds) {
  const minutes = Math.floor(seconds / 60);
  if (!minutes) return t('manualEdit.denoiseBatch.exactSeconds', { seconds });
  return t('manualEdit.denoiseBatch.exact', { minutes, seconds: seconds % 60 });
}
