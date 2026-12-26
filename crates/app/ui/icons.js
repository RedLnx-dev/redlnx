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

// icons.js — Inline SVG icon library for RedLnx desktop client
// All icons use currentColor, 20x20 viewBox, 1.5px stroke, line style unless noted.

const svg = (size, inner) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">${inner}</svg>`;

const svgFilled = (size, inner) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 20 20" fill="currentColor" stroke="none">${inner}</svg>`;

export const ICONS = {
  shift(size = 20) {
    return svg(size, '<path d="M10 3 3.5 10H7v6h6v-6h3.5Z"/>');
  },
  enter(size = 20) {
    return svg(size, '<path d="M16 4v5a3 3 0 0 1-3 3H4M8 8l-4 4 4 4"/>');
  },
  option(size = 20) {
    return svg(size, '<path d="M3 4h4l6 12h4M12 4h5"/>');
  },
  message(size = 20) {
    return svg(size, '<path d="M4.5 3.5h11a2 2 0 0 1 2 2v6.5a2 2 0 0 1-2 2H9.5L5.5 17v-3h-1a2 2 0 0 1-2-2V5.5a2 2 0 0 1 2-2ZM6.5 7.5h7M6.5 10.5h4.5"/>');
  },
  star(size = 20) {
    return svg(size, '<path d="M10 2.6l2.3 4.7 5.2.7-3.8 3.6.9 5.2L10 14.4l-4.6 2.4.9-5.2L2.5 8l5.2-.7Z"/>');
  },
  crop(size = 20) {
    return svg(size, '<path d="M6 2v12h12M2 6h12v12"/>');
  },
  brush(size = 20) {
    return svg(size, '<path d="M17 3 9.5 10.5M8 11.5c-2 0-3 1.3-3 2.9 0 1.2-.7 2.1-2 2.3 3.6 1.1 7.3 0 7.3-3a2.2 2.2 0 0 0-2.3-2.2Z"/>');
  },
  contrast(size = 20) {
    return svg(size, '<circle cx="10" cy="10" r="7"/><path d="M10 3a7 7 0 0 1 0 14Z" fill="currentColor" stroke="none"/>');
  },
  whites(size = 20) {
    return svg(size, '<circle cx="10" cy="10" r="6"/><circle cx="10" cy="10" r="2" fill="currentColor" stroke="none"/>');
  },
  blacks(size = 20) {
    return svg(size, '<circle cx="10" cy="10" r="6" fill="currentColor"/>');
  },
  saturation(size = 20) {
    return svg(size, '<path d="M10 2C8 5 4 8 4 12a6 6 0 0 0 12 0c0-4-4-7-6-10Z"/><path d="M7 12a3 3 0 0 0 3 3"/>');
  },
  vibrance(size = 20) {
    return svg(size, '<circle cx="10" cy="6.5" r="4"/><circle cx="6.5" cy="12.5" r="4"/><circle cx="13.5" cy="12.5" r="4"/>');
  },
  temperature(size = 20) {
    return svg(size, '<path d="M8 11.5V4a2 2 0 0 1 4 0v7.5a4 4 0 1 1-4 0Z"/><path d="M10 7v7M15 5h2M15 8h2"/><circle cx="10" cy="15" r="1" fill="currentColor"/>');
  },
  tint(size = 20) {
    return svg(size, '<path d="m10 2 7 8-7 8-7-8Z"/><path d="m10 2 7 8-7 8Z" fill="currentColor" stroke="none"/>');
  },
  heal(size = 20) {
    return svg(size, `
      <path d="M3 11 11 3a2.8 2.8 0 0 1 4 0l2 2a2.8 2.8 0 0 1 0 4l-8 8a2.8 2.8 0 0 1-4 0l-2-2a2.8 2.8 0 0 1 0-4Z"/>
      <path d="m7 7 6 6M9 5l6 6"/>
      <path d="m5.5 12 .01 .01m2 2 .01 .01m5-8 .01 .01m2 2 .01 .01"/>
    `);
  },
  redEye(size = 20) {
    return svg(size, `
      <path d="M1 10 C1 10 4.5 4 10 4 C15.5 4 19 10 19 10 C19 10 15.5 16 10 16 C4.5 16 1 10 1 10 Z"/>
      <circle cx="10" cy="10" r="3"/>
      <circle cx="10" cy="10" r="1.2" fill="currentColor" stroke="none"/>
    `);
  },
  remove(size = 20) {
    return svg(size, `
      <path d="m11 3 6 6-8.5 8.5H5L2.5 15a1.5 1.5 0 0 1 0-2.1Z"/>
      <path d="m7 7 6 6M8.5 17.5H17"/>
    `);
  },
  clone(size = 20) {
    return svg(size, `
      <path d="M7 11V9c0-1-1-2-1-4a4 4 0 0 1 8 0c0 2-1 3-1 4v2"/>
      <path d="M5 11h10l2 4v2H3v-2l2-4ZM5 19h10"/>
    `);
  },
  flipHorizontal(size = 20) {
    return svg(size, '<path d="M10 2v16" stroke-dasharray="2 2"/><path d="M7 4v12H2zM13 4v12h5z"/>');
  },
  flipVertical(size = 20) {
    return svg(size, '<path d="M2 10h16" stroke-dasharray="2 2"/><path d="M4 7h12V2zM4 13h12v5z"/>');
  },
  rotateLeft(size = 20) {
    return svg(size, '<rect x="7" y="8" width="10" height="9"/><path d="M3 10a7 7 0 0 1 7-7h2"/><path d="M10 1l2 2-2 2"/>');
  },
  rotateRight(size = 20) {
    return svg(size, '<rect x="3" y="8" width="10" height="9"/><path d="M17 10a7 7 0 0 0-7-7H8"/><path d="M10 1L8 3l2 2"/>');
  },

  // ── Navigation (sidebar) ────────────────────────────────────────────

  workspace(size = 20) {
    return svg(size, `
      <rect x="2" y="2" width="7" height="7" rx="1"/>
      <rect x="11" y="2" width="7" height="7" rx="1"/>
      <rect x="2" y="11" width="7" height="7" rx="1"/>
      <rect x="11" y="11" width="7" height="7" rx="1"/>
    `);
  },

  library(size = 20) {
    return svg(size, `
      <rect x="3" y="4" width="14" height="12" rx="1.5"/>
      <rect x="5" y="2" width="10" height="12" rx="1.5" fill="none"/>
      <line x1="6" y1="8" x2="14" y2="8"/>
      <line x1="6" y1="11" x2="11" y2="11"/>
    `);
  },

  catalog(size = 20) {
    return svg(size, `
      <path d="M6 4.5V4a1.5 1.5 0 0 1 1.5-1.5h9A1.5 1.5 0 0 1 18 4v8a1.5 1.5 0 0 1-1.5 1.5H16"/>
      <rect x="2" y="6" width="13" height="11.5" rx="1.5"/>
      <path d="m2.5 15 3.5-3.5 2.5 2.5 2-2 4 4"/>
    `);
  },

  learn(size = 20) {
    return svg(size, `
      <path d="M10 3 L2 7 L10 11 L18 7 Z"/>
      <path d="M4 8.5 L4 13.5 C4 13.5 7 16 10 16 C13 16 16 13.5 16 13.5 L16 8.5"/>
      <line x1="18" y1="7" x2="18" y2="13"/>
    `);
  },

  settings(size = 20) {
    return svg(size, `
      <circle cx="10" cy="10" r="2.5"/>
      <path d="M10 1.5 L10 3.5 M10 16.5 L10 18.5 M1.5 10 L3.5 10 M16.5 10 L18.5 10 M3.4 3.4 L4.8 4.8 M15.2 15.2 L16.6 16.6 M16.6 3.4 L15.2 4.8 M4.8 15.2 L3.4 16.6"/>
    `);
  },

  // ── Genre badges (filled style) ────────────────────────────────────

  concert(size = 20) {
    return svgFilled(size, `
      <path d="M14 3 L14 13 C14 14.66 12.66 16 11 16 C9.34 16 8 14.66 8 13 C8 11.34 9.34 10 11 10 C11.73 10 12.39 10.27 12.9 10.7 L12.5 4.5 L7 5.8 L7 14 C7 15.66 5.66 17 4 17 C2.34 17 1 15.66 1 14 C1 12.34 2.34 11 4 11 C4.73 11 5.39 11.27 5.9 11.7 L5.5 5 L14 3Z"/>
    `);
  },

  wedding(size = 20) {
    return svgFilled(size, `
      <circle cx="7" cy="10" r="4.5" fill="none" stroke="currentColor" stroke-width="1.8"/>
      <circle cx="13" cy="10" r="4.5" fill="none" stroke="currentColor" stroke-width="1.8"/>
    `);
  },

  portrait(size = 20) {
    return svgFilled(size, `
      <circle cx="10" cy="7" r="3.5"/>
      <path d="M3 17.5 C3 13.5 6.13 10.5 10 10.5 C13.87 10.5 17 13.5 17 17.5"/>
    `);
  },

  landscape(size = 20) {
    return svgFilled(size, `
      <path d="M1 16 L6 8 L10 13 L13 9 L19 16 Z"/>
      <circle cx="14.5" cy="5.5" r="2"/>
    `);
  },

  street(size = 20) {
    return svgFilled(size, `
      <path d="M2 17 L2 5 L8 5 L8 17 Z"/>
      <path d="M10 17 L10 3 L16 3 L16 17 Z"/>
      <rect x="3.5" y="7" width="1.5" height="1.5" fill="var(--primary-contrast)"/>
      <rect x="3.5" y="10" width="1.5" height="1.5" fill="var(--primary-contrast)"/>
      <rect x="3.5" y="13" width="1.5" height="1.5" fill="var(--primary-contrast)"/>
      <rect x="11.5" y="5" width="1.5" height="1.5" fill="var(--primary-contrast)"/>
      <rect x="11.5" y="8" width="1.5" height="1.5" fill="var(--primary-contrast)"/>
      <rect x="11.5" y="11" width="1.5" height="1.5" fill="var(--primary-contrast)"/>
      <rect x="13.5" y="5" width="1.5" height="1.5" fill="var(--primary-contrast)"/>
      <rect x="13.5" y="8" width="1.5" height="1.5" fill="var(--primary-contrast)"/>
      <rect x="13.5" y="11" width="1.5" height="1.5" fill="var(--primary-contrast)"/>
    `);
  },

  event(size = 20) {
    return svgFilled(size, `
      <rect x="2" y="4" width="16" height="14" rx="2"/>
      <rect x="2" y="4" width="16" height="4" rx="2"/>
      <rect x="5" y="2" width="1.5" height="3" rx="0.5"/>
      <rect x="13.5" y="2" width="1.5" height="3" rx="0.5"/>
      <circle cx="7" cy="12.5" r="1.2"/>
    `);
  },

  sports(size = 20) {
    return svgFilled(size, `
      <circle cx="12" cy="3.5" r="2"/>
      <path d="M7 8.5 L10 6 L14 7 L16 5.5 L17 6.5 L14.5 8.5 L11.5 7.8 L9.5 9.5 L12 13 L15 17.5 L13.2 18 L10.5 14 L8 16 L7.5 18.5 L5.8 18 L6.5 15 L9 12 L7.5 10 L5 11 L4.5 9.5 Z"/>
    `);
  },

  macro(size = 20) {
    return svgFilled(size, `
      <circle cx="8.5" cy="8.5" r="6" fill="none" stroke="currentColor" stroke-width="1.8"/>
      <line x1="13" y1="13" x2="18" y2="18" stroke="currentColor" stroke-width="1.8"/>
      <circle cx="8.5" cy="8" r="1.5"/>
      <path d="M7.5 8 Q8.5 4.5 10 6.5" fill="none" stroke="currentColor" stroke-width="1"/>
      <path d="M8.5 8 Q6 5 7 6.5" fill="none" stroke="currentColor" stroke-width="1"/>
    `);
  },

  astro(size = 20) {
    return svgFilled(size, `
      <path d="M10 1 L11.8 7 L18 7.5 L13 11.5 L14.8 18 L10 14 L5.2 18 L7 11.5 L2 7.5 L8.2 7 Z"/>
    `);
  },

  food(size = 20) {
    return svgFilled(size, `
      <path d="M6.5 2 L6.5 7 C6.5 8.5 7.5 9.5 9 9.8 L9 17 C9 17.55 9.45 18 10 18 C10.55 18 11 17.55 11 17 L11 9.8 C12.5 9.5 13.5 8.5 13.5 7 L13.5 2" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>
      <line x1="10" y1="2" x2="10" y2="7" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>
    `);
  },

  general(size = 20) {
    return svgFilled(size, `
      <rect x="1" y="5" width="18" height="12" rx="2"/>
      <circle cx="10" cy="11" r="3.5" fill="var(--primary-contrast)"/>
      <circle cx="10" cy="11" r="2"/>
      <rect x="3" y="7" width="3" height="1.5" rx="0.5" fill="var(--primary-contrast)"/>
      <path d="M7 5 L8.5 2.5 L11.5 2.5 L13 5" fill="currentColor"/>
    `);
  },

  // ── UI elements ─────────────────────────────────────────────────────

  camera(size = 20) {
    return svg(size, `
      <rect x="1.5" y="5.5" width="17" height="11" rx="2"/>
      <circle cx="10" cy="11" r="3"/>
      <path d="M7 5.5 L8.5 3 L11.5 3 L13 5.5"/>
    `);
  },

  folder(size = 20) {
    return svg(size, `
      <path d="M2 5 C2 3.9 2.9 3 4 3 L8 3 L10 5.5 L16 5.5 C17.1 5.5 18 6.4 18 7.5 L18 15 C18 16.1 17.1 17 16 17 L4 17 C2.9 17 2 16.1 2 15 Z"/>
    `);
  },

  folderOpen(size = 20) {
    return svg(size, `
      <path d="M2 15 L2 5 C2 3.9 2.9 3 4 3 L8 3 L10 5.5 L16 5.5 C17.1 5.5 18 6.4 18 7.5 L18 9"/>
      <path d="M1 17 L4 10 L19 10 L16 17 Z"/>
    `);
  },

  check(size = 20) {
    return svg(size, `<polyline points="4,10 8,14 16,6"/>`);
  },

  close(size = 20) {
    return svg(size, `
      <line x1="5" y1="5" x2="15" y2="15"/>
      <line x1="15" y1="5" x2="5" y2="15"/>
    `);
  },

  chevronRight(size = 20) {
    return svg(size, `<polyline points="7,4 13,10 7,16"/>`);
  },

  chevronDown(size = 20) {
    return svg(size, `<polyline points="4,7 10,13 16,7"/>`);
  },

  upload(size = 20) {
    return svg(size, `
      <polyline points="6,8 10,4 14,8"/>
      <line x1="10" y1="4" x2="10" y2="13"/>
      <path d="M3 13 L3 16 C3 17.1 3.9 18 5 18 L15 18 C16.1 18 17 17.1 17 16 L17 13"/>
    `);
  },

  download(size = 20) {
    return svg(size, `
      <polyline points="6,11 10,15 14,11"/>
      <line x1="10" y1="3" x2="10" y2="15"/>
      <path d="M3 13 L3 16 C3 17.1 3.9 18 5 18 L15 18 C16.1 18 17 17.1 17 16 L17 13"/>
    `);
  },

  search(size = 20) {
    return svg(size, `
      <circle cx="8.5" cy="8.5" r="5.5"/>
      <line x1="13" y1="13" x2="17.5" y2="17.5"/>
    `);
  },

  filter(size = 20) {
    return svg(size, `<polygon points="2,3 18,3 12,10 12,16 8,18 8,10"/>`);
  },

  play(size = 20) {
    return svg(size, `<polygon points="5,3 17,10 5,17" fill="currentColor" stroke="none"/>`);
  },

  pause(size = 20) {
    return svg(size, `
      <rect x="4" y="3" width="4" height="14" rx="1"/>
      <rect x="12" y="3" width="4" height="14" rx="1"/>
    `);
  },

  refresh(size = 20) {
    return svg(size, `
      <path d="M3.5 10 A6.5 6.5 0 0 1 15.5 5.5"/>
      <polyline points="15.5,2 15.5,5.5 12,5.5"/>
      <path d="M16.5 10 A6.5 6.5 0 0 1 4.5 14.5"/>
      <polyline points="4.5,18 4.5,14.5 8,14.5"/>
    `);
  },

  trash(size = 20) {
    return svg(size, `
      <polyline points="3,5 17,5"/>
      <path d="M7 5 L7 3 C7 2.45 7.45 2 8 2 L12 2 C12.55 2 13 2.45 13 3 L13 5"/>
      <path d="M5 5 L6 17 C6 17.55 6.45 18 7 18 L13 18 C13.55 18 14 17.55 14 17 L15 5"/>
      <line x1="8.5" y1="8" x2="8.5" y2="15"/>
      <line x1="11.5" y1="8" x2="11.5" y2="15"/>
    `);
  },

  edit(size = 20) {
    return svg(size, `
      <path d="M12 3.5 L16.5 8 L7 17.5 L2.5 17.5 L2.5 13 Z"/>
      <line x1="10" y1="5.5" x2="14.5" y2="10"/>
    `);
  },

  tag(size = 20) {
    return svg(size, `
      <path d="M2 3 L11 3 L18 10 L10 18 L2 10 Z"/>
      <circle cx="6.5" cy="6.5" r="1.5" fill="currentColor"/>
    `);
  },

  info(size = 20) {
    return svg(size, `
      <circle cx="10" cy="10" r="8"/>
      <line x1="10" y1="9" x2="10" y2="14"/>
      <circle cx="10" cy="6.5" r="0.75" fill="currentColor" stroke="none"/>
    `);
  },

  warning(size = 20) {
    return svg(size, `
      <path d="M10 2 L18.5 17 L1.5 17 Z"/>
      <line x1="10" y1="8" x2="10" y2="12"/>
      <circle cx="10" cy="14.5" r="0.75" fill="currentColor" stroke="none"/>
    `);
  },

  error(size = 20) {
    return svg(size, `
      <circle cx="10" cy="10" r="8"/>
      <line x1="7" y1="7" x2="13" y2="13"/>
      <line x1="13" y1="7" x2="7" y2="13"/>
    `);
  },

  success(size = 20) {
    return svg(size, `
      <circle cx="10" cy="10" r="8"/>
      <polyline points="6,10 9,13 14,7"/>
    `);
  },

  monitor(size = 20) {
    return svg(size, `
      <rect x="2" y="3" width="16" height="11" rx="1.5"/>
      <line x1="10" y1="14" x2="10" y2="17"/>
      <line x1="6.5" y1="17" x2="13.5" y2="17"/>
    `);
  },
  photo(size = 20) {
    return svg(size, `
      <rect x="2" y="3" width="16" height="14" rx="2"/>
      <circle cx="7" cy="8" r="2"/>
      <polyline points="2,15 7,10 10,13 13,9 18,14"/>
    `);
  },

  sliders(size = 20) {
    return svg(size, `
      <line x1="3" y1="5" x2="17" y2="5"/>
      <circle cx="13" cy="5" r="2" fill="currentColor"/>
      <line x1="3" y1="10" x2="17" y2="10"/>
      <circle cx="7" cy="10" r="2" fill="currentColor"/>
      <line x1="3" y1="15" x2="17" y2="15"/>
      <circle cx="11" cy="15" r="2" fill="currentColor"/>
    `);
  },

  sparkle(size = 20) {
    return svg(size, `
      <path d="M10 2 L11.5 7.5 L17 9 L11.5 10.5 L10 16 L8.5 10.5 L3 9 L8.5 7.5 Z" fill="currentColor" stroke="none"/>
      <path d="M15 1 L15.5 3 L17.5 3.5 L15.5 4 L15 6 L14.5 4 L12.5 3.5 L14.5 3 Z" fill="currentColor" stroke="none"/>
    `);
  },

  sun(size = 20) {
    return svg(size, `
      <circle cx="10" cy="10" r="3.5"/>
      <line x1="10" y1="2" x2="10" y2="4.5"/>
      <line x1="10" y1="15.5" x2="10" y2="18"/>
      <line x1="2" y1="10" x2="4.5" y2="10"/>
      <line x1="15.5" y1="10" x2="18" y2="10"/>
      <line x1="4.34" y1="4.34" x2="6.11" y2="6.11"/>
      <line x1="13.89" y1="13.89" x2="15.66" y2="15.66"/>
      <line x1="15.66" y1="4.34" x2="13.89" y2="6.11"/>
      <line x1="6.11" y1="13.89" x2="4.34" y2="15.66"/>
    `);
  },

  moon(size = 20) {
    return svg(size, `
      <path d="M15.5 11.5 A7 7 0 1 1 8.5 4.5 A5.5 5.5 0 0 0 15.5 11.5 Z"/>
    `);
  },

  keyboard(size = 20) {
    return svg(size, `
      <rect x="1" y="4" width="18" height="12" rx="2"/>
      <line x1="4" y1="8" x2="5.5" y2="8"/>
      <line x1="7.5" y1="8" x2="9" y2="8"/>
      <line x1="11" y1="8" x2="12.5" y2="8"/>
      <line x1="14.5" y1="8" x2="16" y2="8"/>
      <line x1="4" y1="11" x2="5.5" y2="11"/>
      <line x1="7.5" y1="11" x2="9" y2="11"/>
      <line x1="11" y1="11" x2="12.5" y2="11"/>
      <line x1="14.5" y1="11" x2="16" y2="11"/>
      <line x1="6" y1="14" x2="14" y2="14"/>
    `);
  },

  export(size = 20) {
    return svg(size, `
      <polyline points="12,3 17,3 17,17 3,17 3,3 8,3"/>
      <polyline points="7,7 10,3 13,7"/>
      <line x1="10" y1="3" x2="10" y2="13"/>
    `);
  },

  plus(size = 20) {
    return svg(size, `
      <line x1="10" y1="4" x2="10" y2="16"/>
      <line x1="4" y1="10" x2="16" y2="10"/>
    `);
  },

  minus(size = 20) {
    return svg(size, `<line x1="4" y1="10" x2="16" y2="10"/>`);
  },

  eye(size = 20) {
    return svg(size, `
      <path d="M1 10 C1 10 4.5 4 10 4 C15.5 4 19 10 19 10 C19 10 15.5 16 10 16 C4.5 16 1 10 1 10 Z"/>
      <circle cx="10" cy="10" r="3"/>
    `);
  },

  // A pixel heart on a 7x6 grid, with square joins so its steps stay sharp;
  // a favourite fills it from CSS (`fill: currentColor`).
  heart(size = 20) {
    return svg(size, '<path stroke-linejoin="miter" d="M4.5 3.4H8.9V5.6H11.1V3.4H15.5V5.6H17.7V10H15.5V12.2H13.3V14.4H11.1V16.6H8.9V14.4H6.7V12.2H4.5V10H2.3V5.6H4.5Z"/>');
  },
  eyeOff(size = 20) {
    return svg(size, `
      <path d="M1 10 C1 10 4.5 4 10 4 C11.2 4 12.3 4.3 13.3 4.8"/>
      <path d="M16.5 7 C18 8.5 19 10 19 10 C19 10 15.5 16 10 16 C8.8 16 7.7 15.7 6.7 15.2"/>
      <circle cx="10" cy="10" r="3"/>
      <line x1="3" y1="17" x2="17" y2="3"/>
    `);
  },

  arrowLeft(size = 20) {
    return svg(size, `
      <line x1="3" y1="10" x2="17" y2="10"/>
      <polyline points="8,5 3,10 8,15"/>
    `);
  },

  arrowRight(size = 20) {
    return svg(size, `
      <line x1="3" y1="10" x2="17" y2="10"/>
      <polyline points="12,5 17,10 12,15"/>
    `);
  },

  layers(size = 20) {
    return svg(size, `
      <polygon points="10,2 18,7 10,12 2,7"/>
      <polyline points="2,10 10,15 18,10"/>
      <polyline points="2,13 10,18 18,13"/>
    `);
  },

  dropzone(size = 20) {
    return svg(size, `
      <path d="M4 2 L2 2 L2 4" stroke-dasharray="0"/>
      <path d="M16 2 L18 2 L18 4" stroke-dasharray="0"/>
      <path d="M2 16 L2 18 L4 18" stroke-dasharray="0"/>
      <path d="M18 16 L18 18 L16 18" stroke-dasharray="0"/>
      <line x1="6" y1="2" x2="8" y2="2" stroke-dasharray="2 2"/>
      <line x1="12" y1="2" x2="14" y2="2" stroke-dasharray="2 2"/>
      <line x1="6" y1="18" x2="8" y2="18" stroke-dasharray="2 2"/>
      <line x1="12" y1="18" x2="14" y2="18" stroke-dasharray="2 2"/>
      <line x1="2" y1="6" x2="2" y2="8" stroke-dasharray="2 2"/>
      <line x1="2" y1="12" x2="2" y2="14" stroke-dasharray="2 2"/>
      <line x1="18" y1="6" x2="18" y2="8" stroke-dasharray="2 2"/>
      <line x1="18" y1="12" x2="18" y2="14" stroke-dasharray="2 2"/>
      <polyline points="7,9 10,12 13,9"/>
      <line x1="10" y1="5" x2="10" y2="12"/>
    `);
  },
};
