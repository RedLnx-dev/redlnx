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

// Island entry: AppShell (nav) into the topbar root and StatusBar into the
// footer root, around the vanilla <main>. Loaded as a module from <head> in
// index.shell.html so it mounts before the partial scripts and app.js's
// DOMContentLoaded setup, which look footer ids up by getElementById. Deferred
// modules run after parse, so the mount targets exist.
import { mount } from 'svelte';
import AppShell from './organisms/AppShell.svelte';
import StatusBar from './molecules/StatusBar.svelte';
import ToastHost from './organisms/ToastHost.svelte';
import ShortcutHost from './organisms/ShortcutHost.svelte';
import { listen } from '../../core/tauri.js';
import { installShortcutDispatcher } from '../../core/shortcuts.js';
import { applyUiMotion } from './motion-preference.js';
import { warmMotion } from './motion/motion-gl.js';
import { presets } from './motion/presets.js';
import { moodRose } from './motion/surfaces.js';

applyUiMotion();
installShortcutDispatcher();
// The main window loads hidden behind the launcher: the shaders of the overlays and of the Mood
// surfaces compile meanwhile. The logo effects (the launcher's, the batch denoise's) stay out:
// warming them decodes the logo textures on this thread and keeps them for the session.
const LOGO_EFFECTS = new Set([presets.wordglitch.effectId, presets.logopixel.effectId]);
warmMotion([
  ...Object.values(presets)
    .map((preset) => preset.effectId)
    .filter((effectId) => !LOGO_EFFECTS.has(effectId)),
  moodRose,
]);

const topbarRoot = document.getElementById('app-shell-topbar-root');
if (topbarRoot) {
  mount(AppShell, { target: topbarRoot });
}

// Toasts: one host into the always-present #toast-container. shared/toast.js
// (vanilla) dispatches redlnx:toast; this host renders the stack.
const toastRoot = document.getElementById('toast-container');
if (toastRoot) {
  mount(ToastHost, { target: toastRoot });
}

const shortcutRoot = document.getElementById('shortcut-layer-root');
if (shortcutRoot) {
  mount(ShortcutHost, { target: shortcutRoot });
}

if (listen) {
  listen('media-inserted', (event) => {
    const media = event?.payload || {};
    window.dispatchEvent(new CustomEvent('redlnx:media-inserted', { detail: media }));
  }).catch(() => {});
}

const footerRoot = document.getElementById('app-shell-footer-root');
if (footerRoot) {
  // The dev-only chips render only in internal builds. build.rs strips the
  // `redlnx-build-internal` meta (it carries data-internal-nav) from public
  // builds, so its absence == public build means chips hidden, no internal-UI leak.
  const internal = Boolean(document.querySelector('meta[name="redlnx-build-internal"]'));
  mount(StatusBar, { target: footerRoot, props: { internal } });
}
