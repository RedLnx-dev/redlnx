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

// Shared earmark allowlist for the `just orphans` inventory probes.
//
// The scene-inspector + dataset subsystem is earmarked for a separate fork and
// still reached via the DATASET / SCENE footer chips, so the probes label it
// EARMARK instead of counting it as orphaned. These lists are the inventory's
// only policy knob; everything else is reachability.

// UI files (relative to crates/app/ui) whose path contains any of these
// segments belong to the earmarked subsystem.
export const EARMARK_UI_PATH_SEGMENTS = [
  'features/dataset/',
  'features/scene-inspector/',
];

// Partials (relative to crates/app/ui) earmarked for the fork.
export const EARMARK_PARTIALS = [
  'partials/_internal/section-dataset.html',
  'partials/_internal/section-scene-inspector.html',
  'partials/_internal/dataset-modals.html',
];

// Rust #[tauri::command]s earmarked for the fork. A command is earmarked if its
// name contains any of these substrings (case-insensitive).
export const EARMARK_CMD_SUBSTRINGS = [
  'scene',
  'dataset',
  'label',
  'tagger',
  'ollama',
];

export function isEarmarkedUiPath(rel) {
  const p = rel.replaceAll('\\', '/');
  return EARMARK_UI_PATH_SEGMENTS.some((seg) => p.includes(seg));
}

export function isEarmarkedPartial(rel) {
  const p = rel.replaceAll('\\', '/');
  return EARMARK_PARTIALS.includes(p);
}

export function isEarmarkedCmd(name) {
  const n = name.toLowerCase();
  return EARMARK_CMD_SUBSTRINGS.some((s) => n.includes(s));
}
