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

import { manualEdit } from './store-bridge.js';
import { toCanvas, toDisplay, withMode, withSourceMode } from './retouch-source.js';

const KEY = 'redlnx.manualEdit.retouch.tool';
const modes = ['remove', 'heal', 'clone', 'red_eye'];
const sources = ['independent', 'aligned', 'perspective'];
const defaults = { mode: 'remove', source_mode: 'independent', shape: 'brush', radius: 0.03, feather: 0.5, opacity: 1, flow: 100 };
function load() {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? '{}');
    const result = { ...defaults };
    if (modes.includes(saved.mode)) result.mode = saved.mode;
    if (sources.includes(saved.source_mode)) result.source_mode = saved.source_mode;
    if (['spot', 'brush'].includes(saved.shape)) result.shape = saved.shape;
    if (Number.isFinite(saved.flow)) result.flow = Math.max(0, Math.min(100, saved.flow));
    for (const key of ['radius', 'feather', 'opacity']) {
      if (Number.isFinite(saved[key])) result[key] = Math.max(key === 'radius' ? 0.001 : 0, Math.min(key === 'radius' ? 0.5 : 1, saved[key]));
    }
    return result;
  } catch { return { ...defaults }; }
}

// `frame`: the overlay's canvas-display maps (`toDisplay`), null while it has none.
// `activeId`: the correction chosen to be edited; `lastId`: the removal just
// painted, which only Delete and a straight extension still reach.
export const retouchTool = $state({ ...load(), activeId: '', lastId: '', creating: true, pending: false, sourceError: false, sourceAnchor: null, width: 1, height: 1, frame: null, detecting: false, redEyeStatus: '' });

export function setRetouchSetting(field, value) {
  retouchTool[field] = value;
  const saved = Object.fromEntries(Object.keys(defaults).map((key) => [key, retouchTool[key]]));
  try { localStorage.setItem(KEY, JSON.stringify(saved)); } catch { /* Storage can be unavailable. */ }
}

/// A setting for the next correction, and for the selected one when there is one.
export function updateRetouchSetting(field, value) {
  setRetouchSetting(field, value);
  const spots = manualEdit.getState().adjustments?.spots ?? [];
  const stored = spots.find((spot) => spot.id === retouchTool.activeId);
  if (!stored) return;
  const frame = retouchTool.frame;
  const selected = frame ? toDisplay(stored, frame) : stored;
  const next = field === 'flow' ? { ...selected, stroke: { ...selected.stroke, flow: value } }
    : field === 'source_mode' ? withSourceMode(selected, value, retouchTool.width, retouchTool.height)
      : field === 'mode' ? withMode(selected, value)
        : { ...selected, [field]: value };
  const spot = frame ? toCanvas(next, frame) : next;
  manualEdit.setAdjustmentField('spots', spots.map((entry) => entry.id === spot.id ? spot : entry));
}

/// The size, softness and density sliders of `current` (the selected
/// correction or the tool), and a brush's flow, for the panel and the brush picker.
export function retouchSpecs(current, brush) {
  const percent = (field, min, max, step, defaultValue) => ({
    labelKey: `manualEdit.retouch.${brush && field === 'opacity' ? 'density' : field}`,
    min, max, step, defaultValue, suffix: '%',
    value: current[field] * 100, commit: (value) => updateRetouchSetting(field, value / 100),
  });
  return [
    percent('radius', 0.1, 50, 0.1, 3),
    percent('feather', 0, 100, 1, 50),
    percent('opacity', 0, 100, 1, 100),
    ...(brush ? [{
      labelKey: 'manualEdit.retouch.flow', min: 0, max: 100, step: 1, defaultValue: 100, suffix: '%',
      value: current.stroke?.flow ?? retouchTool.flow, commit: (value) => updateRetouchSetting('flow', value),
    }] : []),
  ];
}

export function selectRetouch(id) {
  retouchTool.activeId = id ?? '';
  retouchTool.lastId = '';
  retouchTool.creating = !id;
  retouchTool.sourceError = false;
}
