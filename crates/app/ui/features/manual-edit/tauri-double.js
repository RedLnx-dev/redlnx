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

class FakeChannel {
  constructor() {
    this.onmessage = () => {};
  }
}

export const tauriDouble = {
  invoked: [],
  invokeArgs: [],
  registeredChannels: 0,
  openedPaths: [],
  liveChannel: null,
  cameraPreviewBody: new ArrayBuffer(0),
  cameraRequests: [],
  ackArgs: [],
  lastSubscriptionId: null,
  scopeCalls: 0,
  scopeReadoutBody: new ArrayBuffer(0),
  scopeDemands: [],
  holdNativeViewport: false,
  heldNativeViewportCalls: [],
};

export function releaseHeldNativeViewport() {
  const held = tauriDouble.heldNativeViewportCalls.shift();
  held?.release(null);
  return held?.viewport ?? null;
}

const testWindow = new EventTarget();
testWindow.__TAURI__ = {
  core: {
    Channel: FakeChannel,
    invoke: (command, args) => {
      tauriDouble.invoked.push(command);
      tauriDouble.invokeArgs.push({ command, args });
      if (command === 'subscribe_render_frames') {
        tauriDouble.registeredChannels += 1;
        tauriDouble.liveChannel = args.channel;
        tauriDouble.lastSubscriptionId = tauriDouble.registeredChannels;
        return Promise.resolve(tauriDouble.lastSubscriptionId);
      }
      if (command === 'open_render_session') {
        tauriDouble.openedPaths.push(args.path);
        return Promise.resolve({ photo_path: args.path });
      }
      if (command === 'load_camera_preview_jpeg') {
        tauriDouble.cameraRequests.push(args.path);
        return Promise.resolve(tauriDouble.cameraPreviewBody);
      }
      if (command === 'take_scope_readout') {
        tauriDouble.scopeCalls += 1;
        return Promise.resolve(tauriDouble.scopeReadoutBody);
      }
      if (command === 'set_scope_demand') {
        tauriDouble.scopeDemands.push(args?.demand ?? null);
        return Promise.resolve(null);
      }
      if (command === 'set_native_preview_viewport' && tauriDouble.holdNativeViewport) {
        return new Promise((resolve) => {
          tauriDouble.heldNativeViewportCalls.push({ viewport: args.viewport, release: resolve });
        });
      }
      if (command === 'list_photo_variants') return Promise.resolve([]);
      if (command === 'ack_render_frame') {
        tauriDouble.ackArgs.push({
          subscriptionId: args?.subscriptionId ?? null,
          deliveryIndex: args?.deliveryIndex ?? null,
        });
        return Promise.resolve(null);
      }
      return Promise.resolve(null);
    },
  },
  event: {
    listen: () => Promise.resolve(() => {}),
  },
};
// The footer's auto-reset schedules on window, as it does in the webview.
testWindow.setTimeout = (callback, ms) => setTimeout(callback, ms);
testWindow.clearTimeout = (handle) => clearTimeout(handle);
globalThis.window = testWindow;

const testDocument = new EventTarget();
testDocument.documentElement = { dataset: { motion: 'on' } };
const bodyClasses = new Set();
testDocument.body = {
  classList: {
    add: (...names) => names.forEach((name) => bodyClasses.add(name)),
    contains: (name) => bodyClasses.has(name),
    remove: (...names) => names.forEach((name) => bodyClasses.delete(name)),
  },
};
testDocument.getElementById = () => null;
globalThis.document = testDocument;

