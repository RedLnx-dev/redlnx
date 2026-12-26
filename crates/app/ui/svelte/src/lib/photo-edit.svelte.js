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
import { untrack } from 'svelte';
import * as manualEdit from '../../features/manual-edit/state.js';

class Field {
  value = $state.raw();
  constructor(value) {
    this.value = value;
  }
}

// One signal per field of an immutable object: a reader wakes when a field it
// read changes, not at every change of the object. `sync` takes the next object;
// `children` names the fields that are views themselves.
function fieldView(children = {}) {
  const fields = new Map();
  // Which fields there are: what a reader of a missing field, or of all of them, waits for.
  const shape = new Field(0);
  let current = null;

  const view = new Proxy(Object.freeze({}), {
    get(_, key) {
      const field = fields.get(key);
      if (field) return field.value;
      void shape.value;
      return current?.[key];
    },
    has(_, key) {
      void shape.value;
      return current !== null && key in current;
    },
    ownKeys() {
      void shape.value;
      return current ? Reflect.ownKeys(current) : [];
    },
    getOwnPropertyDescriptor(_, key) {
      void shape.value;
      return current && key in current
        ? { value: view[key], enumerable: true, configurable: true, writable: false }
        : undefined;
    },
  });

  function sync(next) {
    const previous = current;
    current = next;
    let reshaped = false;
    for (const key of next ? Object.keys(next) : []) {
      if (previous && previous[key] === next[key] && fields.has(key)) continue;
      const child = children[key];
      child?.sync(next[key]);
      const value = child && next[key] ? child.view : next[key];
      const field = fields.get(key);
      if (field) field.value = value;
      else {
        fields.set(key, new Field(value));
        reshaped = true;
      }
    }
    for (const [key, field] of fields) {
      if (next && key in next) continue;
      field.value = undefined;
      reshaped ||= Boolean(previous && key in previous);
    }
    if (reshaped) shape.value += 1;
  }

  return { view, sync };
}

const state = fieldView({ adjustments: fieldView() });
manualEdit.subscribe((next) => untrack(() => state.sync(next)));

/**
 * The manual-edit state, read field by field: `photoEdit.photoPath`,
 * `photoEdit.adjustments?.exposure`. The values are the store's own objects.
 * `photoEdit` and `photoEdit.adjustments` never change identity: a reader that
 * compares, keeps or sends the whole develop takes it from `$manualEditStore`.
 */
export const photoEdit = state.view;
