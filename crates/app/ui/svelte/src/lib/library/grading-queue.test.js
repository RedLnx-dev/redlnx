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
import { createGradingQueue } from './grading-queue.js';

function harness() {
  const writes = [];
  const visible = new Map();
  const queue = createGradingQueue({
    keyOf: (asset) => asset.id,
    apply: (asset, change) => ({ ...asset, ...change }),
    publish: (asset) => visible.set(asset.id, asset),
    save: (asset, change) => new Promise((resolve, reject) => {
      writes.push({ asset, change, resolve, reject });
    }),
  });
  return { queue, writes, visible };
}

test('rapid gestures update immediately and persist in order without stale acknowledgements', async () => {
  const { queue, writes, visible } = harness();
  const photo = { id: 'a', rating: 0, pick: false };
  const first = queue(photo, { rating: 2 });
  const second = queue(photo, { pick: true });
  const third = queue(photo, { rating: 5 });
  expect(visible.get('a')).toEqual({ id: 'a', rating: 5, pick: true });
  expect(writes).toHaveLength(1);
  writes[0].resolve();
  await first;
  expect(visible.get('a').rating).toBe(5);
  expect(writes[1].asset).toEqual({ id: 'a', rating: 2, pick: false });
  writes[1].resolve();
  await second;
  expect(writes[2].asset).toEqual({ id: 'a', rating: 2, pick: true });
  writes[2].resolve();
  await third;
  expect(visible.get('a')).toEqual({ id: 'a', rating: 5, pick: true });
});

test('a failed write rolls back only that gesture while queued changes still save', async () => {
  const { queue, writes, visible } = harness();
  const photo = { id: 'a', rating: 1, pick: false };
  const first = queue(photo, { rating: 4 }).catch((error) => error.message);
  const second = queue(photo, { pick: true });
  writes[0].reject(new Error('disk full'));
  expect(await first).toBe('disk full');
  expect(visible.get('a')).toEqual({ id: 'a', rating: 1, pick: true });
  expect(writes[1].asset.rating).toBe(1);
  writes[1].resolve();
  await second;
});

test('navigating to another photo does not wait for the previous photo to save', async () => {
  const { queue, writes, visible } = harness();
  const first = queue({ id: 'a', rating: 0 }, { rating: 1 });
  const second = queue({ id: 'b', rating: 0 }, { rating: 5 });
  expect(writes).toHaveLength(2);
  expect(visible.get('b').rating).toBe(5);
  writes[1].resolve();
  await second;
  expect(visible.get('a').rating).toBe(1);
  writes[0].resolve();
  await first;
});
