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
  // The one mounted toast surface (bottom-right, above the status bar): the
  // toast-store queue, one Toast
  // per entry. Vanilla showToast (shared/toast.js) dispatches `redlnx:toast`,
  // translated into pushToast here so the vanilla bundle never imports this
  // runes module. A toast closes after its duration (the store's timer) or on
  // its action; one with no duration stays until acted on or dismissed.
  import { toastIn } from '../lib/motion-transitions.js';
  import { t } from '../lib/i18n.js';
  import Toast from '../atoms/Toast.svelte';
  import { toasts, pushToast, dismissToast } from '../lib/toast-store.svelte.js';

  const COLLAPSED_DEPTH = 3;

  let expanded = $state(false);
  const stack = $derived([...toasts].reverse());

  $effect(() => {
    const onToast = ({ detail }) => {
      const id = pushToast(detail);
      detail.dismiss = () => dismissToast(id);
    };
    window.addEventListener('redlnx:toast', onToast);
    return () => window.removeEventListener('redlnx:toast', onToast);
  });
</script>

<div
  class="toast-stack"
  class:expanded
  role="region"
  aria-label="Notifications"
  onpointerenter={() => (expanded = true)}
  onpointerleave={() => (expanded = false)}
  onfocusin={() => (expanded = true)}
  onfocusout={() => (expanded = false)}
>
  {#each stack as toast, depth (toast.id)}
    <div
      class="slot"
      class:sunk={!expanded && depth >= COLLAPSED_DEPTH}
      style:--depth={depth}
      transition:toastIn={{ x: 0, y: 16 }}
    >
      <div class="lift">
        <Toast
          tone={toast.tone}
          title={toast.title}
          message={toast.message}
          countLabel={toast.count > 1 ? t('common.toastCount', { count: toast.count }) : ''}
          action={toast.action}
          onaction={() => {
            toast.onaction?.();
            dismissToast(toast.id);
          }}
          dismissLabel={toast.duration == null ? t('common.close') : ''}
          ondismiss={() => dismissToast(toast.id)}
          fixed={false}
        />
      </div>
    </div>
  {/each}
</div>

<style>
  /* The newest toast sits at the foot; older ones peek above it, and the stack
     opens upward under the pointer. */
  .toast-stack {
    position: fixed;
    right: var(--space-md);
    bottom: var(--space-3xl);
    z-index: var(--z-toast);
    display: grid;
    align-items: end;
    justify-items: end;
  }

  .slot {
    grid-area: 1 / 1;
    z-index: calc(100 - var(--depth));
    transition: opacity var(--dur-fade) var(--ease-out);
  }

  .lift {
    transform: translateY(calc(var(--depth) * var(--space-xs) * -1)) scale(calc(1 - var(--depth) * 0.05));
    transform-origin: bottom center;
    transition: transform var(--dur-base) var(--ease-out);
  }

  .toast-stack:not(.expanded) .slot {
    opacity: calc(1 - var(--depth) * 0.3);
  }

  .sunk {
    opacity: 0;
    pointer-events: none;
  }

  .expanded {
    display: flex;
    flex-direction: column-reverse;
    gap: var(--space-xs);
  }

  .expanded .slot {
    grid-area: auto;
  }

  .expanded .lift {
    transform: none;
  }


</style>
