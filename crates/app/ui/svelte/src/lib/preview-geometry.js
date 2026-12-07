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

export function previewContentRect(image, root) {
  const naturalWidth = image?.naturalWidth || 0;
  const naturalHeight = image?.naturalHeight || 0;
  if (!naturalWidth || !naturalHeight || !root) return null;
  const imageRect = image.getBoundingClientRect();
  const rootRect = root.getBoundingClientRect();
  const fit = Math.min(imageRect.width / naturalWidth, imageRect.height / naturalHeight);
  const width = naturalWidth * fit;
  const height = naturalHeight * fit;
  return {
    x: imageRect.left + (imageRect.width - width) / 2 - rootRect.left,
    y: imageRect.top + (imageRect.height - height) / 2 - rootRect.top,
    width,
    height,
  };
}

export function previewDimensions(width, height, longestSide) {
  const longest = Math.max(width, height, 1);
  const scale = Math.min(1, longestSide / longest);
  return {
    width: Math.max(1, Math.round(width * scale)),
    height: Math.max(1, Math.round(height * scale)),
  };
}

export function previewGeometryChanged(previous, next) {
  if (!previous) return true;
  return ['x', 'y', 'width', 'height'].some((key) => Math.abs(previous[key] - next[key]) > 0.5);
}

// Coordinates from viewer-pick-session are fractions of the displayed JPEG,
// not of the CSS box (which may contain letterboxing and be zoomed/panned).
export function previewPixelAt(point, image) {
  if (!point || !image?.complete || !image.naturalWidth || !image.naturalHeight ||
      !Number.isFinite(point.x) || !Number.isFinite(point.y) ||
      point.x < 0 || point.x > 1 || point.y < 0 || point.y > 1) return null;
  return {
    x: Math.round(point.x * (image.naturalWidth - 1)),
    y: Math.round(point.y * (image.naturalHeight - 1)),
  };
}

// Mean of the marked 5×5 DISPLAY patch in an RGBA raster. This is not the
// pre-develop linear source sample used by the white-balance solver.
export function meanPreviewRgb(rgba, width, left, top) {
  if (!rgba || !Number.isInteger(width) || width < 5 ||
      !Number.isInteger(left) || left < 0 || left + 5 > width ||
      !Number.isInteger(top) || top < 0 ||
      rgba.length < (top + 5) * width * 4) return null;
  const sum = [0, 0, 0];
  for (let row = top; row < top + 5; row++) {
    for (let col = left; col < left + 5; col++) {
      for (let channel = 0; channel < 3; channel++) {
        sum[channel] += rgba[(row * width + col) * 4 + channel];
      }
    }
  }
  return sum.map(value => Math.round(value / 25));
}

// A patch worth neutralizing is lit, unclipped and flat: shadows are mostly
// noise, clipped channels lost their ratio, and texture mixes surfaces.
const NEUTRAL_MIN_LEVEL = 40;
const NEUTRAL_CLIP_LEVEL = 250;
const NEUTRAL_MAX_TEXTURE = 0.08;

export function neutralPatchIssue(rgba, width, left, top) {
  const mean = meanPreviewRgb(rgba, width, left, top);
  if (!mean) return 'unavailable';
  if (Math.max(...mean) < NEUTRAL_MIN_LEVEL) return 'dark';
  const luma = [];
  for (let row = top; row < top + 5; row++) {
    for (let col = left; col < left + 5; col++) {
      const at = (row * width + col) * 4;
      if (Math.max(rgba[at], rgba[at + 1], rgba[at + 2]) >= NEUTRAL_CLIP_LEVEL) return 'clipped';
      luma.push(0.2126 * rgba[at] + 0.7152 * rgba[at + 1] + 0.0722 * rgba[at + 2]);
    }
  }
  const average = luma.reduce((sum, value) => sum + value, 0) / luma.length;
  const spread = Math.sqrt(luma.reduce((sum, value) => sum + (value - average) ** 2, 0) / luma.length);
  return spread / Math.max(average, 1) > NEUTRAL_MAX_TEXTURE ? 'textured' : null;
}

export function loupePosition(point, width, height, viewportWidth, viewportHeight, gap = 24) {
  const margin = 12;
  const x = point.clientX + gap + width <= viewportWidth - margin
    ? point.clientX + gap : point.clientX - gap - width;
  const y = point.clientY + gap + height <= viewportHeight - margin
    ? point.clientY + gap : point.clientY - gap - height;
  return {
    x: Math.max(margin, Math.min(viewportWidth - margin - width, x)),
    y: Math.max(margin, Math.min(viewportHeight - margin - height, y)),
  };
}
