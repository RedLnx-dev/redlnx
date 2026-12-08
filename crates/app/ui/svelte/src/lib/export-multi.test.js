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

import { describe, expect, test } from 'bun:test';
import { buildMultiTargets, selectedExportPresets } from './export-multi.js';
import { exportSizeFromPixels, exportSizeInPixels } from './export-size.js';
import { formatWritesPhysicalResolution, outputProfileForFormat } from './export-options.js';

const store = new Map();
globalThis.localStorage = {
  getItem: (key) => (store.has(key) ? store.get(key) : null),
  setItem: (key, value) => store.set(key, String(value)),
  removeItem: (key) => store.delete(key),
};

const PRESETS = [
  { id: 'a', name: 'Web JPEG', options: { format: 'jpg', quality: 85, maxDimension: 2048 } },
  { id: 'b', name: 'Print TIFF', options: { format: 'tiff', outputProfile: 'adobe-rgb' } },
  { id: 'c', name: 'Proof PNG 16', options: { format: 'png16' } },
];

const ROWS = [
  'C:\\shoot\\_DSC0001.ARW',
  'C:\\shoot\\_DSC0002.ARW',
  'D:\\other\\_DSC0001.ARW',
];

describe('multi-target build', () => {
  test('active edits and other recipe drafts reach their own output targets without changing saved recipes', () => {
    const original = structuredClone(PRESETS);
    const selected = selectedExportPresets({
      presets: PRESETS,
      checkedIds: ['a', 'b'],
      activeId: 'a',
      currentOptions: { ...PRESETS[0].options, quality: 91, maxDimension: 3000 },
      drafts: { b: { ...PRESETS[1].options, maxDimension: 6000, resolutionDpi: 600 } },
    });
    const targets = buildMultiTargets({ presets: selected, rows: ROWS, nameTemplate: '{name}', separateFolders: true });
    expect(targets.map((target) => [target.format, target.maxDimension, target.resolutionDpi])).toEqual([
      ['jpg', 3000, 300], ['tiff', 6000, 600],
    ]);
    expect(targets[0].quality).toBe(91);
    expect(PRESETS).toEqual(original);
  });

  test('a single checked recipe uses its visible overrides', () => {
    const [selected] = selectedExportPresets({
      presets: PRESETS, checkedIds: ['b'], activeId: 'b',
      currentOptions: { format: 'png16', maxDimension: 4096, resolutionDpi: 240 },
    });
    const [target] = buildMultiTargets({ presets: [selected], rows: ROWS, nameTemplate: '{name}', separateFolders: true });
    expect(target.format).toBe('png16');
    expect(target.outputNames[0]).toBe('DSC0001.png');
    expect(target.maxDimension).toBe(4096);
  });

  test('print dimensions convert to pixel limits while pixel units remain independent of DPI', () => {
    expect(exportSizeInPixels(2.54, 'cm', 300)).toBe(300);
    expect(exportSizeInPixels(8, 'in', 300)).toBe(2400);
    expect(exportSizeInPixels(8, 'in', 600)).toBe(4800);
    expect(exportSizeInPixels(2048, 'px', 600)).toBe(2048);
    expect(exportSizeFromPixels(2400, 'cm', 300)).toBeCloseTo(20.32);
    expect(exportSizeInPixels(Infinity, 'cm', 300)).toBe(0);
  });
  test('every name is unique inside its target and carries the format extension', () => {
    const targets = buildMultiTargets({
      presets: PRESETS,
      rows: ROWS,
      nameTemplate: '{name}',
      separateFolders: true,
    });
    expect(targets[0].outputNames).toEqual(['DSC0001.jpg', 'DSC0002.jpg', 'DSC0001-2.jpg']);
    expect(targets[1].outputNames).toEqual(['DSC0001.tiff', 'DSC0002.tiff', 'DSC0001-2.tiff']);
    expect(targets[2].outputNames).toEqual(['DSC0001.png', 'DSC0002.png', 'DSC0001-2.png']);
  });

  test('the template drives the stem, the counter is per target', () => {
    const [target] = buildMultiTargets({
      presets: [PRESETS[0]],
      rows: ROWS,
      nameTemplate: '{preset}-{n:2}-{name}',
      separateFolders: false,
    });
    expect(target.outputNames).toEqual([
      'Web JPEG-01-DSC0001.jpg',
      'Web JPEG-02-DSC0002.jpg',
      'Web JPEG-03-DSC0001.jpg',
    ]);
  });

  test('separateFolders moves the folder, never the name', () => {
    const args = { presets: PRESETS, rows: ROWS, nameTemplate: '{name}' };
    const split = buildMultiTargets({ ...args, separateFolders: true });
    const flat = buildMultiTargets({ ...args, separateFolders: false });
    expect(split.map((target) => target.subfolder)).toEqual([
      'Web JPEG',
      'Print TIFF',
      'Proof PNG 16',
    ]);
    expect(flat.map((target) => target.subfolder)).toEqual([null, null, null]);
    expect(flat.map((target) => target.outputNames)).toEqual(
      split.map((target) => target.outputNames),
    );
  });

  test('a lone preset writes to the chosen folder even when folders are split', () => {
    const [target] = buildMultiTargets({
      presets: [PRESETS[1]],
      rows: ROWS,
      nameTemplate: '{name}',
      separateFolders: true,
    });
    expect(target.subfolder).toBeNull();
  });

  test('targets carry DPI while capability stays format-specific', () => {
    const targets = buildMultiTargets({
      presets: [
        { id: 'print', name: 'Print', options: { format: 'tiff', resolutionDpi: 600 } },
        { id: 'web', name: 'Web', options: { format: 'webp', resolutionDpi: 240 } },
      ],
      rows: ROWS,
      nameTemplate: '{name}',
      separateFolders: false,
    });
    expect(targets.map((target) => target.resolutionDpi)).toEqual([600, 240]);
    expect(formatWritesPhysicalResolution('tiff')).toBe(true);
    expect(formatWritesPhysicalResolution('webp')).toBe(false);
    expect(formatWritesPhysicalResolution('webp-lossless')).toBe(false);
    expect(formatWritesPhysicalResolution('avif')).toBe(false);
    expect(outputProfileForFormat('avif', 'display-p3')).toBe('display-p3');
    expect(outputProfileForFormat('tiff32f', 'adobe-rgb')).toBe('rec2020');
    expect(outputProfileForFormat('png16', 'display-p3')).toBe('display-p3');
  });
});
