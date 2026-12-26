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

// Launcher page driver: invokes the idempotent app_warmup command and renders
// its per-step progress events. External file because the CSP (script-src
// 'self') forbids inline scripts. Rust owns the handover: this page never
// shows or closes windows.
import { messages } from './i18n/locales/en.js';
import { blockWebviewKeys } from './core/webview-keys.js';

blockWebviewKeys();

(function () {
  'use strict';

  // ETAs are medians: only a step twice as slow is worth flagging.
  const LATE_FACTOR = 2;
  const STEPS = Array.from(document.querySelectorAll('#steps li'), (li) => li.dataset.step);
  const TOTAL = STEPS.length;
  const finished = new Set();
  const bootStarted = performance.now();
  const bar = document.getElementById('bar');
  const segments = new Map(STEPS.map((step) => [step, bar.appendChild(document.createElement('i'))]));
  let running = null;

  const seconds = (ms) => `${(ms / 1000).toFixed(1)}s`;
  const late = (elapsedMs, expectedMs) => Boolean(expectedMs) && elapsedMs > expectedMs * LATE_FACTOR;

  function tick() {
    const now = performance.now();
    document.getElementById('boot-clock').textContent = `T+${seconds(now - bootStarted)}`;
    if (!running || running.copying) return;
    const elapsed = now - running.startedAt;
    if (!late(elapsed, running.expectedMs)) return;
    running.eta.classList.add('late');
    running.eta.textContent = `ETA +${seconds(elapsed - running.expectedMs)}`;
  }

  const clock = setInterval(tick, 80);
  // On a first launch no catalog is set yet: the steps that read one have
  // nothing to warm, which is not a fallback. A set catalog that is missing
  // still is.
  const CATALOG_STEPS = new Set(['catalog', 'library', 'folders', 'collections']);
  let noCatalog = false;

  function row(step) {
    return document.querySelector(`#steps li[data-step="${step}"]`);
  }

  // A line under a step for what it is doing now: the row's own columns are
  // too narrow for a sentence.
  function note(el) {
    let line = el.querySelector('.note');
    if (!line) {
      line = document.createElement('span');
      line.className = 'note';
      el.append(line);
    }
    return line;
  }

  function render(payload) {
    const el = row(payload.step);
    if (!el) return;
    el.className = payload.status;
    segments.get(payload.step).className = payload.status;
    const state = el.querySelector('.state');
    const eta = el.querySelector('.eta');
    if (payload.status === 'running') {
      state.textContent = '[ RUN ]';
      // The copy a catalog upgrade makes first reports its bytes: a step that
      // moves is not late.
      if (payload.copy) {
        const percent = Math.floor((100 * payload.copy.copiedBytes) / payload.copy.totalBytes);
        eta.classList.remove('late');
        eta.textContent = '';
        note(el).textContent = messages.launcher.upgradeCopy.replace('{percent}', percent);
        running = { eta, copying: true };
        return;
      }
      eta.textContent = payload.expectedMs ? `ETA ${seconds(payload.expectedMs)}` : '';
      running = { eta, expectedMs: payload.expectedMs, startedAt: performance.now() };
      return;
    }
    const copied = running?.copying;
    running = null;
    el.querySelector('.note')?.remove();
    eta.textContent = '';
    eta.classList.remove('late');
    state.classList.toggle('late', payload.status === 'done' && !copied && late(payload.elapsedMs, payload.expectedMs));
    const status = payload.status === 'failed' && noCatalog && CATALOG_STEPS.has(payload.step) ? 'skipped' : payload.status;
    el.className = status;
    segments.get(payload.step).className = status;
    if (status === 'done') state.textContent = `[ OK ${seconds(payload.elapsedMs)} ]`;
    else if (status === 'skipped') state.textContent = '[ DEFER ]';
    else state.textContent = '[ FALLBACK ]';
    finished.add(payload.step);
    // Progress = completed steps (whatever their outcome), never time.
    const count = document.getElementById('count');
    count.textContent = `${String(finished.size).padStart(2, '0')}/${String(TOTAL).padStart(2, '0')}`;
    if (finished.size < TOTAL) return;
    // Rust holds the handover until the main window paints: that wait is the READY beat.
    tick();
    clearInterval(clock);
    count.textContent = messages.launcher.ready;
    document.querySelector('.frame').classList.add('ready');
  }

  const tauri = window.__TAURI__;
  if (!tauri) return;
  tauri.core
    .invoke('catalog_status')
    .then((status) => (noCatalog = !status?.path && !status?.missing), () => {})
    .then(() => tauri.event.listen('app-warmup-progress', (event) => render(event.payload)))
    .then(() => tauri.core.invoke('app_warmup'))
    .catch(() => {
      // The Rust watchdog shows the main window regardless; nothing to do.
    });
})();
