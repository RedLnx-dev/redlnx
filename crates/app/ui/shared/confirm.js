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

// Async `window.confirm()`, which returns without prompting in Tauri's webview
// on some platforms.
//
// Usage:
//   const ok = await confirmDialog({
//     title: 'Delete substyle?',
//     message: 'The trained model file will also be removed.',
//     confirmLabel: 'Delete',
//     destructive: true,
//   });
//   if (!ok) return;
//
// Focus starts on cancel; Escape dismisses.

let activeOverlay = null;

export function confirmDialog({
  title = 'Confirm',
  message = '',
  confirmLabel = 'Confirm',
  cancelLabel = 'Cancel',
  destructive = false,
} = {}) {
  return new Promise((resolve) => {
    // Only one confirm at a time — bailing out keeps focus management sane
    // if some accidental double-trigger happens.
    if (activeOverlay) {
      resolve(false);
      return;
    }

    const overlay = document.createElement('div');
    overlay.className = 'confirm-overlay';
    overlay.innerHTML = `
      <div class="confirm-modal" role="dialog" aria-modal="true" aria-labelledby="confirm-title">
        <h3 id="confirm-title" class="confirm-title">${escapeHtml(title)}</h3>
        ${message ? `<p class="confirm-message">${escapeHtml(message)}</p>` : ''}
        <div class="confirm-actions">
          <button type="button" class="btn-secondary btn-small" data-confirm="cancel">${escapeHtml(cancelLabel)}</button>
          <button type="button" class="${destructive ? 'btn-danger' : 'btn-primary'} btn-small" data-confirm="ok">${escapeHtml(confirmLabel)}</button>
        </div>
      </div>
    `;
    document.body.appendChild(overlay);
    activeOverlay = overlay;

    const close = (result) => {
      document.removeEventListener('keydown', onKey);
      overlay.remove();
      activeOverlay = null;
      resolve(result);
    };

    const onKey = (event) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        close(false);
      } else if (event.key === 'Enter') {
        event.preventDefault();
        close(true);
      }
    };

    overlay.querySelector('[data-confirm="cancel"]').addEventListener('click', () => close(false));
    overlay.querySelector('[data-confirm="ok"]').addEventListener('click', () => close(true));
    overlay.addEventListener('click', (event) => {
      // Click on the dim backdrop closes as cancel; clicks on the modal
      // body must not bubble out and trigger this.
      if (event.target === overlay) close(false);
    });

    document.addEventListener('keydown', onKey);

    // Focus cancel by default for destructive actions so an accidental
    // Enter does not blow away data; primary for benign confirms.
    const focusTarget = overlay.querySelector(
      destructive ? '[data-confirm="cancel"]' : '[data-confirm="ok"]'
    );
    focusTarget?.focus();
  });
}

function escapeHtml(value) {
  return String(value)
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#039;');
}
