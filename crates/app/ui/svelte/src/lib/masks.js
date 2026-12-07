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

import { t } from './i18n.js';

/// Landscape regions besides the sky: each creates a Sky mask with that
/// `region`, and one UperNet pass produces them all.
export const LANDSCAPE_REGIONS = [
  'Mountains',
  'Water',
  'Vegetation',
  'NaturalGround',
  'ArtificialGround',
  'Architecture',
];
/// New mask menu: model-drawn Smart masks, then geometric ones. Person parts
/// and landscape regions are options of Subject and Background.
export const MASK_FAMILIES = [
  { key: 'smart', types: ['Subject', 'Background', 'Sky'] },
  { key: 'geometric', types: ['Brush', 'Linear', 'Radial', 'LuminanceRange', 'ColorRange', 'DepthRange'] },
];
export const SEMANTIC_MASK_TYPES = new Set(['Subject', 'Sky', 'Background', 'DepthRange']);
/// Drawn on the viewer from the render's own selection of the mask.
export const SELECTION_MAP_TYPES = new Set(['Range', 'DepthRange', 'Combined']);
export const OVERLAY_MASK_TYPES = new Set(['Subject', 'Sky', 'Background', 'Radial', 'Linear', 'Brush', ...SELECTION_MAP_TYPES]);

export function maskType(mask) {
  return Object.keys(mask ?? {})[0] ?? 'Unknown';
}

export function maskData(mask) {
  return mask?.[maskType(mask)] ?? {};
}

/// What the photographer chose: a person's parts or an object found by a
/// gesture, a Sky mask's landscape region, a Range mask's colour or luminance
/// band, else the mask type.
export function maskKind(mask) {
  const type = maskType(mask);
  const data = maskData(mask);
  if (type === 'Subject' && isPeopleMask(mask)) return 'People';
  if (type === 'Subject' && data.selection?.Object) return 'Object';
  if (type === 'Sky') return data.region ?? 'Sky';
  if (type !== 'Range') return type;
  const color = !!data.color_range?.enabled;
  const luminance = !!data.luminance_range?.enabled;
  if (color !== luminance) return color ? 'ColorRange' : 'LuminanceRange';
  if (!color && data.raw?.type_id === 1) return 'ColorRange';
  if (!color && data.raw?.type_id === 2) return 'LuminanceRange';
  return 'Range';
}

export function maskId(mask) {
  return maskData(mask).id ?? '';
}

/// Overlay raster key: selection (geometry for Radial/Linear, identity for
/// semantic kinds) and photo, never the local adjustments, which leave the
/// weight map unchanged.
export function maskOverlaySignature(mask, photoPath, width, height) {
  const type = maskType(mask);
  const data = maskData(mask);
  const frame = `${photoPath ?? ''}|${width ?? 0}x${height ?? 0}`;
  if (type === 'Radial') {
    return [
      type,
      data.id,
      data.center_x,
      data.center_y,
      data.radius,
      data.feather,
      data.aspect_ratio,
      data.invert,
      frame,
    ].join('|');
  }
  if (type === 'Linear') {
    return [
      type,
      data.id,
      data.start_x,
      data.start_y,
      data.end_x,
      data.end_y,
      data.width,
      data.invert,
      frame,
    ].join('|');
  }
  return [type, data.id, frame].join('|');
}

export function createMask(type) {
  const id = crypto.randomUUID();
  const adjustments = defaultMaskAdjustments();
  const variants = {
    DepthRange: {
      id,
      name: 'Depth Range',
      enabled: true,
      depth_ref: '',
      near: 0,
      far: 0.5,
      feather: 0.05,
      adjustments,
    },
    Subject: {
      id,
      name: 'Subject',
      enabled: true,
      density: 100,
      invert: false,
      people_options: {
        all_people: true,
        face: true,
        eyes: false,
        eyebrows: false,
        nose: false,
        mouth: false,
        hair: false,
        skin: false,
        clothing: false,
        person_index: null,
        confidence_threshold: 0.7,
      },
      adjustments,
    },
    Background: {
      id,
      name: 'Background',
      enabled: true,
      density: 100,
      linked_subject_id: null,
      adjustments,
    },
    Sky: {
      id,
      name: 'Sky',
      enabled: true,
      density: 100,
      include_horizon: true,
      horizon_blend: 50,
      invert: false,
      adjustments,
    },
    Radial: {
      id,
      name: 'Radial Gradient',
      enabled: true,
      center_x: 0.5,
      center_y: 0.5,
      radius: 0.3,
      feather: 0.5,
      angle: 0,
      aspect_ratio: 1,
      invert: false,
      adjustments,
    },
    Linear: {
      id,
      name: 'Linear Gradient',
      enabled: true,
      // Across the middle of the frame, where it is seen: top to bottom over
      // its centre half.
      start_x: 0.5,
      start_y: 0.25,
      end_x: 0.5,
      end_y: 0.75,
      width: 0.5,
      angle: 90,
      invert: false,
      adjustments,
    },
    Brush: {
      id,
      name: 'Brush',
      enabled: true,
      strokes: [],
      density: 100,
      auto_mask: false,
      show_overlay: true,
      adjustments,
    },
    Range: {
      id,
      name: 'Range',
      enabled: true,
      color_range: {
        enabled: true,
        sampled_color: [128, 128, 128],
        hue_center: 0,
        hue_width: 30,
        hue_feather: 10,
        sat_min: 0,
        sat_max: 100,
        sat_feather: 10,
        color_amount: 0,
        sample_type: null,
        point_models: [],
        invert: false,
      },
      luminance_range: {
        enabled: true,
        min: 0,
        max: 100,
        feather: 10,
        invert: false,
        raw_range: null,
        sample_type: null,
        depth_sample_info: null,
      },
      smoothness: 50,
      refinement: 50,
      show_overlay: true,
      raw: { type_id: null, version: null, map_info: null },
      adjustments,
    },
  };
  if (LANDSCAPE_REGIONS.includes(type)) {
    return { Sky: { ...variants.Sky, name: t(`manualEdit.masks.types.${type}`), region: type } };
  }
  if (type === 'ColorRange' || type === 'LuminanceRange') {
    const color = type === 'ColorRange';
    return { Range: {
      ...variants.Range,
      name: color ? 'Color Range' : 'Luminance Range',
      color_range: { ...variants.Range.color_range, enabled: color },
      luminance_range: { ...variants.Range.luminance_range, enabled: !color },
    } };
  }
  return { [type]: variants[type] };
}

/// The selection a click on a person draws, in place of `data`'s: the mask
/// keeps its name, switch and adjustments.
export function withClickSelection(data, id) {
  const { selection: _selection, ...rest } = data;
  return {
    ...rest,
    id,
    people_options: { ...createMask('Subject').Subject.people_options, all_people: false, skin: true },
  };
}

/// A Sky mask's landscape region other than the sky itself, else null.
export function landscapeRegion(mask) {
  const data = maskData(mask);
  return maskType(mask) === 'Sky' && data.region && data.region !== 'Sky' ? data.region : null;
}

function isLandscapeLeaf(mask) {
  return maskType(mask) === 'Background' || !!landscapeRegion(mask);
}

/// The background a photographer means: Background with the sky subtracted,
/// a group the XMP mask format reads back as it is.
export function backgroundWithoutSky({ id, name, enabled = true, adjustments = defaultMaskAdjustments() }) {
  const part = (type) => ({ [type]: { ...maskData(createMask(type)), adjustments: defaultMaskAdjustments() } });
  return { Combined: { id, name, enabled, adjustments, mode: 'Subtract', components: [part('Background'), part('Sky')] } };
}

export function isBackgroundWithoutSky(mask) {
  const data = maskData(mask);
  return maskType(mask) === 'Combined' && data.mode === 'Subtract' && data.components.length === 2 &&
    maskType(data.components[0]) === 'Background' && maskType(data.components[1]) === 'Sky' && !landscapeRegion(data.components[1]);
}

/// The whole background, a landscape region, or a mask adding regions: what
/// the Background mask's region ticks edit.
export function isLandscapeMask(mask) {
  const data = maskData(mask);
  return isLandscapeLeaf(mask) || isBackgroundWithoutSky(mask) ||
    (maskType(mask) === 'Combined' && data.mode === 'Add' && data.components.every(isLandscapeLeaf));
}

/// Drawn from a person's parts rather than the shared subject.
export function isPeopleMask(mask) {
  const data = maskData(mask);
  return maskType(mask) === 'Subject' && (data.selection === 'People' || (/^ed17ed/i.test(data.id ?? '') &&
    (data.people_options?.all_people === true || data.people_options?.person_index != null)));
}

/// A top-level mask's own name; the codec names an unnamed XMP group
/// `Combined`.
export function maskOwnName(mask) {
  const name = (maskData(mask).name ?? '').trim();
  return name && !(maskType(mask) === 'Combined' && name === 'Combined') ? name : '';
}

/// A name the app gave (`Mask N`, `Person N`, a type's own name), which
/// follows what the mask selects; one the photographer typed stays.
export function isGeneratedName(name) {
  if (!name || name === 'Subject') return true;
  const numbered = (key) => new RegExp(`^${t(key, { number: '#' }).replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace('#', '\\d+')}$`);
  return numbered('manualEdit.masks.maskNumber').test(name) || numbered('manualEdit.masks.faceParts.personNumber').test(name) ||
    ['Background', ...LANDSCAPE_REGIONS].some((type) => t(`manualEdit.masks.types.${type}`) === name);
}

/// The first `Mask N` no top-level mask is named yet.
export function nextMaskName(masks) {
  const used = new Set((masks ?? []).map((mask) => maskData(mask).name));
  let number = (masks ?? []).length + 1;
  while (used.has(t('manualEdit.masks.maskNumber', { number }))) number += 1;
  return t('manualEdit.masks.maskNumber', { number });
}

export function semanticPreviewArgs(mask) {
  const type = maskType(mask);
  const data = maskData(mask);
  return {
    maskId: data.id,
    maskKind: type === 'Sky' ? (data.region ?? 'Sky') : type,
    density: data.density ?? 100,
    invert: !!data.invert,
  };
}

export function defaultMaskAdjustments() {
  return {
    selection_refinement: {
      expand_pct: 0,
      border_pct: 0,
      feather_pct: 0,
    },
    temperature: 0,
    tint: 0,
    skin_tone: 0,
    exposure: 0,
    contrast: 0,
    highlights: 0,
    shadows: 0,
    whites: 0,
    blacks: 0,
    clarity: 0,
    texture: 0,
    dehaze: 0,
    vibrance: 0,
    saturation: 0,
    sharpness: 0,
    noise_reduction: 0,
    moire: 0,
    defringe: 0,
    hue_shift: 0,
    toning_hue: 0,
    toning_saturation: 0,
    grain: 0,
    curve_refine_saturation: 0,
    point_colors: null,
    native_point_colors: [],
    curves: null,
  };
}

export const LOCAL_CURVE_CHANNELS = ['main', 'red', 'green', 'blue'];

/// The XMP local curve payload is `"x,y"` strings on the 0..255 grid (as the
/// global point curve); the editor works in 0..1.
export function localCurvePoints(payload, channel) {
  const raw = payload?.[channel];
  if (!Array.isArray(raw)) return null;
  const points = raw
    .map((entry) => String(entry).split(','))
    .filter((parts) => parts.length >= 2)
    .map((parts) => ({ input: Number(parts[0]) / 255, output: Number(parts[1]) / 255 }))
    .filter((point) => Number.isFinite(point.input) && Number.isFinite(point.output));
  return points.length >= 2 ? points : null;
}

export function withLocalCurvePoints(payload, channel, points) {
  const next = { main: [], red: [], green: [], blue: [], ...(payload ?? {}) };
  next[channel] = points.map(
    (point) =>
      `${Math.round(Math.min(1, Math.max(0, point.input)) * 255)},` +
      `${Math.round(Math.min(1, Math.max(0, point.output)) * 255)}`,
  );
  return LOCAL_CURVE_CHANNELS.some((key) => next[key].length >= 2) ? next : null;
}

export function localCurveIsIdentity(payload) {
  return !LOCAL_CURVE_CHANNELS.some((channel) => {
    const points = localCurvePoints(payload, channel);
    if (!points) return false;
    return points.some((point) => Math.abs(point.input - point.output) > 1 / 255);
  });
}
