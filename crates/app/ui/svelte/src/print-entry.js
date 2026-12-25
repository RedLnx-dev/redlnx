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

// Dedicated print window entrypoint: loads the rendered full-resolution page
// images at exact physical @page dimensions and invokes the platform print
// dialog via Rust (`WebviewWindow::print()`).

import { fileSrc, invoke } from '../../core/tauri.js';
import { initDesktopHardening } from '../../core/desktop-hardening.js';
import { setLanguage, t } from '../../i18n/index.js';

initDesktopHardening();

async function boot() {
  try {
    const { language } = JSON.parse(localStorage.getItem('redlnx.settings.v1') || '{}');
    if (language) setLanguage(language);
  } catch {
    void 0;
  }
  const root = document.getElementById('print-root');
  if (!root) return;

  let session;
  try {
    session = await invoke('print_session_pages');
  } catch (error) {
    root.textContent = String(error);
    return;
  }
  if (!session?.pages?.length) {
    await invoke('print_close_session').catch(() => {});
    return;
  }

  const first = session.pages[0];
  const dynamicRules = document.createElement('style');
  dynamicRules.textContent =
    `@page { size: ${first.widthMm}mm ${first.heightMm}mm; margin: 0; }\n` +
    `@media print { .print-sheet { width: ${first.widthMm}mm; height: ${first.heightMm}mm; } }`;
  document.head.appendChild(dynamicRules);

  const toolbar = document.createElement('header');
  toolbar.className = 'print-toolbar';

  const meta = document.createElement('div');
  meta.className = 'print-toolbar-meta';
  const heading = document.createElement('strong');
  heading.textContent = t('print.windowTitle', {
    pages: t(session.pages.length === 1 ? 'print.pageOne' : 'print.pageMany', { count: session.pages.length }),
    width: Math.round(first.widthMm),
    height: Math.round(first.heightMm),
  });
  meta.appendChild(heading);
  if (session.profileUnused) {
    const note = document.createElement('span');
    note.textContent = t('print.colorDriverNote');
    meta.appendChild(note);
  }
  toolbar.appendChild(meta);

  const actions = document.createElement('div');
  actions.className = 'print-toolbar-actions';

  const triggerPrint = () => invoke('print_trigger_window').catch((err) => console.error(err));

  const printBtn = document.createElement('button');
  printBtn.type = 'button';
  printBtn.className = 'print-btn primary';
  printBtn.textContent = t('print.print');
  printBtn.addEventListener('click', triggerPrint);
  actions.appendChild(printBtn);

  if (session.pdfPath) {
    const pdfBtn = document.createElement('button');
    pdfBtn.type = 'button';
    pdfBtn.className = 'print-btn';
    pdfBtn.textContent = t('print.openPdf');
    pdfBtn.addEventListener('click', () => invoke('open_print_sheet').catch(() => {}));
    actions.appendChild(pdfBtn);
  }

  const closeBtn = document.createElement('button');
  closeBtn.type = 'button';
  closeBtn.className = 'print-btn';
  closeBtn.textContent = t('common.close');
  closeBtn.addEventListener('click', () => invoke('print_close_session').catch(() => window.close()));
  actions.appendChild(closeBtn);

  toolbar.appendChild(actions);
  root.appendChild(toolbar);

  const container = document.createElement('main');
  container.className = 'print-sheets';
  const decodePromises = [];
  for (const page of session.pages) {
    const img = document.createElement('img');
    img.className = 'print-sheet';
    img.src = fileSrc(page.path);
    img.alt = '';
    img.decoding = 'sync';
    container.appendChild(img);
    decodePromises.push(img.decode().catch(() => {}));
  }
  root.appendChild(container);

  window.addEventListener('keydown', (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'p' && !event.repeat) {
      void triggerPrint();
    } else if (event.key === 'Escape') {
      void invoke('print_close_session').catch(() => window.close());
    }
  });

  await Promise.all(decodePromises);
  // Wait one paint frame so WKWebView / WebKitGTK / WebView2 lay out the
  // decoded images before capturing the print document.
  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  await triggerPrint();
}

void boot();
