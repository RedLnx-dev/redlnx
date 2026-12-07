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

import { normalizeDefinition, sameMark, toWireDefinition } from './watermark.js';
import { watermarkDefinitionSave } from './watermark-bridge.js';

const DONE_KEY = 'redlnx.export.watermark.migrated.v1';
const PRESETS_KEY = 'redlnx.export.presets.v1';
const OPTIONS_KEY = 'redlnx.export.options.v1';

function readJson(key, fallback) {
  try {
    return JSON.parse(localStorage.getItem(key) || '') ?? fallback;
  } catch (_) {
    return fallback;
  }
}

/// The legacy shape: one mark, one kind, and ONE margin standing for both axes.
function legacyToDefinition(name, legacy) {
  if (!legacy || legacy.kind === 'none') return null;
  const margin = Number(legacy.margin);
  const placement = {
    anchor: legacy.anchor,
    offsetX: Number.isFinite(margin) ? margin : undefined,
    offsetY: Number.isFinite(margin) ? margin : undefined,
    scale: legacy.scale,
    opacity: legacy.opacity,
  };
  if (legacy.kind === 'image') {
    if (!String(legacy.reference || '').trim()) return null;
    return normalizeDefinition({
      name,
      layers: [{ kind: 'image', reference: legacy.reference, placement }],
    });
  }
  if (!String(legacy.template || '').trim()) return null;
  return normalizeDefinition({
    name,
    layers: [{ kind: 'text', template: legacy.template, placement }],
  });
}

function legacySources() {
  const sources = [];
  const lastUsed = readJson(OPTIONS_KEY, {});
  if (lastUsed?.watermark) sources.push({ name: 'Watermark', legacy: lastUsed.watermark });
  const presets = readJson(PRESETS_KEY, []);
  if (Array.isArray(presets)) {
    for (const preset of presets) {
      if (preset?.options?.watermark) {
        sources.push({
          name: String(preset.name || 'Watermark').trim() || 'Watermark',
          legacy: preset.options.watermark,
        });
      }
    }
  }
  return sources;
}

/// Move every watermark the export presets carried into the library, once, as
/// named entries; identical marks fold into one. The presets keep the field,
/// which is no longer read. Returns the names that landed. The done flag is
/// written even with nothing to move, so this runs at most once.
export async function migrateLegacyWatermarks(existing = []) {
  if (localStorage.getItem(DONE_KEY)) return [];
  const sources = legacySources();
  const kept = existing.map(normalizeDefinition);
  const migrated = [];
  for (const source of sources) {
    const candidate = legacyToDefinition(source.name, source.legacy);
    if (!candidate) continue;
    if (kept.some((entry) => sameMark(entry, candidate))) continue;
    let name = candidate.name;
    let suffix = 2;
    while (kept.some((entry) => entry.name === name)) {
      name = `${candidate.name} ${suffix}`;
      suffix += 1;
    }
    const stored = { ...candidate, name };
    try {
      await watermarkDefinitionSave(toWireDefinition(stored));
      kept.push(stored);
      migrated.push(name);
    } catch (_) {
      // A definition that will not save leaves the flag unwritten, so the next
      // open tries again rather than losing the user's mark.
      return migrated;
    }
  }
  try {
    localStorage.setItem(DONE_KEY, JSON.stringify({ migrated }));
  } catch (_) {}
  return migrated;
}
