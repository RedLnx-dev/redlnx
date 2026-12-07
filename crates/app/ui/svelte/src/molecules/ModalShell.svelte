<!--
  RedLnx - 2026 - Read the manifesto : https://redlnx.dev
  Agpl3 - © Daniele Di Egidio


                   ▄
                   █   ▄
                  █▀  ▄▀
                ▄██▒▄▄█
               ▄███▄▄███▄▄
     ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
       ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
         ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
            ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
           ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
           ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
          ████▀▀▒▒▒▒▒▀██▄
         ██▀▀       ▒▒▒███
        ▀▀              ▀▀█

     "The old world is dying, and the new world struggles to be born: now is the time of monsters."
     A. Gramsci

-->

<script>
  import { tick } from 'svelte';
  import { portal } from '../lib/portal.js';
  import { modalScrim, modalSurface } from '../lib/motion-transitions.js';
  import { topModalDialog } from '../lib/shortcut-bridge.js';

  let {
    open = true,
    modal = true,
    keepMounted = false,
    overlayClass,
    dialogClass,
    label,
    labelledby,
    describedby,
    onclose,
    onkeydown,
    onconfirm,
    closeOnBackdrop = true,
    closeOnEscape = true,
    usePortal = false,
    children,
  } = $props();

  let dialog = $state();

  function maybePortal(node) {
    if (usePortal) return portal(node);
  }

  function focusableElements(root = dialog) {
    if (!root) return [];
    return [...root.querySelectorAll('a[href], button, input, select, textarea, summary, [tabindex]')]
      .filter((node) => !node.disabled && node.getAttribute('tabindex') !== '-1'
        && node.getClientRects().length > 0 && !node.closest('[inert]'));
  }

  function handleBackdrop(event) {
    if (closeOnBackdrop && event.target === event.currentTarget) onclose?.();
  }

  function handleKeydown(event) {
    if (!open || !modal || event.defaultPrevented) return;
    if (topModalDialog() !== dialog) return;
    onkeydown?.(event);
    if (event.defaultPrevented) return;
    if (event.key === 'Escape' && closeOnEscape) {
      event.preventDefault();
      onclose?.();
      return;
    }
    if (event.key === 'Enter' && onconfirm && !event.isComposing && !event.repeat &&
        !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey &&
        !event.target.closest?.('textarea, [contenteditable="true"], [role="listbox"], [role="menu"]')) {
      event.preventDefault();
      onconfirm();
      return;
    }
    if (event.key !== 'Tab') return;
    const focusable = focusableElements();
    if (!focusable.length) {
      event.preventDefault();
      dialog?.focus();
      return;
    }
    const first = focusable[0];
    const last = focusable.at(-1);
    if (event.shiftKey && (document.activeElement === first || !dialog.contains(document.activeElement))) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && (document.activeElement === last || !dialog.contains(document.activeElement))) {
      event.preventDefault();
      first.focus();
    }
  }

  function focusEntry(root) {
    const target = root.querySelector('[autofocus]') || focusableElements(root)[0] || root;
    target.focus();
    if (typeof target.select === 'function' && target.value) target.select();
  }

  // Focus enters the dialog only while it is the top one: a dialog that opens
  // under a higher one waits. On close it goes back where it came from, or
  // into the dialog now on top when that one did not hold it.
  $effect(() => {
    if (!open || !modal) return;
    const previous = document.activeElement;
    let node = null;
    tick().then(() => {
      if (!open || !dialog) return;
      node = dialog;
      if (topModalDialog() === node) focusEntry(node);
    });
    return () => {
      void tick().then(() => {
        const active = document.activeElement;
        if (active && active !== document.body && !node?.contains(active)) return;
        const next = topModalDialog();
        if (next && next !== node && !next.contains(previous)) focusEntry(next);
        else previous?.focus?.();
      });
    };
  });
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open || keepMounted}
  <div class={overlayClass} class:modal-kept-closed={!open} inert={!open} aria-hidden={!open} role="presentation" use:maybePortal onclick={handleBackdrop} in:modalScrim>
    <div
      bind:this={dialog}
      class={dialogClass}
      role="dialog"
      aria-modal={modal ? 'true' : undefined}
      aria-label={label || undefined}
      aria-labelledby={labelledby || undefined}
      aria-describedby={describedby || undefined}
      tabindex="-1"
      in:modalSurface
    >
      {@render children()}
    </div>
  </div>
{/if}

<style>
  .modal-kept-closed { display: none; }
</style>
