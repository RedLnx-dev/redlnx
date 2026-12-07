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

import { expect, test } from 'bun:test';
import { maskOverlaySignature } from './masks.js';

const radial = (overrides = {}) => ({
  Radial: {
    id: 'radial-1',
    name: 'Radial Gradient',
    enabled: true,
    center_x: 0.5,
    center_y: 0.5,
    radius: 0.3,
    feather: 0.5,
    angle: 0,
    aspect_ratio: 1,
    invert: false,
    adjustments: { exposure: 0 },
    ...overrides,
  },
});

const linear = (overrides = {}) => ({
  Linear: {
    id: 'linear-1',
    name: 'Linear Gradient',
    enabled: true,
    start_x: 0,
    start_y: 0,
    end_x: 0,
    end_y: 1,
    width: 0.5,
    angle: 90,
    invert: false,
    adjustments: { exposure: 0 },
    ...overrides,
  },
});

const subject = (overrides = {}) => ({
  Subject: {
    id: 'subject-1',
    name: 'Subject',
    enabled: true,
    feather: 0,
    density: 100,
    invert: false,
    adjustments: { exposure: 0 },
    ...overrides,
  },
});

test('a local adjustment does not move the overlay signature', () => {
  const before = maskOverlaySignature(radial(), 'photo.raw', 6000, 4000);

  expect(maskOverlaySignature(radial({ adjustments: { exposure: 1.5 } }), 'photo.raw', 6000, 4000)).toBe(before);
  expect(maskOverlaySignature(linear({ adjustments: { contrast: 20 } }), 'photo.raw', 6000, 4000)).toBe(
    maskOverlaySignature(linear(), 'photo.raw', 6000, 4000),
  );
  expect(maskOverlaySignature(subject({ adjustments: { exposure: 2 } }), 'photo.raw', 6000, 4000)).toBe(
    maskOverlaySignature(subject(), 'photo.raw', 6000, 4000),
  );
});

test('radial and linear geometry move the overlay signature', () => {
  const before = maskOverlaySignature(radial(), 'photo.raw', 6000, 4000);
  expect(maskOverlaySignature(radial({ center_x: 0.6 }), 'photo.raw', 6000, 4000)).not.toBe(before);
  expect(maskOverlaySignature(radial({ radius: 0.5 }), 'photo.raw', 6000, 4000)).not.toBe(before);
  expect(maskOverlaySignature(radial({ invert: true }), 'photo.raw', 6000, 4000)).not.toBe(before);

  const line = maskOverlaySignature(linear(), 'photo.raw', 6000, 4000);
  expect(maskOverlaySignature(linear({ end_y: 0.5 }), 'photo.raw', 6000, 4000)).not.toBe(line);
  expect(maskOverlaySignature(linear({ width: 0.25 }), 'photo.raw', 6000, 4000)).not.toBe(line);
});

test('a different mask or photo frame moves the overlay signature', () => {
  const before = maskOverlaySignature(radial(), 'photo.raw', 6000, 4000);
  expect(maskOverlaySignature(radial({ id: 'radial-2' }), 'photo.raw', 6000, 4000)).not.toBe(before);
  expect(maskOverlaySignature(radial(), 'other.raw', 6000, 4000)).not.toBe(before);
  expect(maskOverlaySignature(radial(), 'photo.raw', 4000, 6000)).not.toBe(before);
});
