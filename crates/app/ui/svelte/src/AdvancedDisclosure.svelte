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
  import { t } from './lib/i18n.js';

  let { storageKey, trigger, children } = $props();
  let open = $state(readOpen());

  function readOpen() {
    try {
      return localStorage.getItem(`redlnx.manualEdit.advanced.${storageKey}`) === '1';
    } catch (_) {
      return false;
    }
  }

  function toggleOpen() {
    open = !open;
    try {
      localStorage.setItem(`redlnx.manualEdit.advanced.${storageKey}`, open ? '1' : '0');
    } catch (_) {
      return;
    }
  }

  function handleTriggerClick(event) {
    const target = event.target;
    if (!(target instanceof Element)) return;
    if (target.closest('input, select, textarea, button, a, [role="button"]')) return;
    toggleOpen();
  }

  function localTrigger(node) {
    node.addEventListener('click', handleTriggerClick);
    return {
      destroy() {
        node.removeEventListener('click', handleTriggerClick);
      },
    };
  }
</script>

<div class="me-disclosure" class:is-open={open}>
  <div class="me-disclosure-trigger" use:localTrigger>
    {@render trigger?.()}
    <button
      class="me-disclosure-tab"
      type="button"
      aria-label={t('manualEdit.advanced')}
      aria-expanded={open}
      onclick={toggleOpen}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="m6 4 4 4-4 4" />
      </svg>
    </button>
  </div>
  <div class="me-disclosure-rows" class:is-open={open}>
    <div class="me-disclosure-body" inert={!open}>
      {@render children?.()}
    </div>
  </div>
</div>

<style>
  .me-disclosure,
  .me-disclosure-trigger {
    position: relative;
  }
  /* The indent this disclosure sits at, read before its body adds its own. */
  .me-disclosure {
    --me-disclosure-outer: var(--me-label-indent, 0px);
  }
  .me-disclosure-trigger {
    cursor: pointer;
  }
  .me-disclosure-tab {
    position: absolute;
    top: 50%;
    left: calc(-1 * var(--space-md));
    display: grid;
    width: var(--space-md);
    height: var(--slider-hit-size);
    padding: 0;
    place-items: center;
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: var(--radius-sm);
    transform: translateY(-50%);
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      background var(--dur-fast) var(--ease-hover);
  }
  .me-disclosure-tab:hover,
  .me-disclosure-tab:focus-visible {
    color: var(--text-bright);
    background: var(--bg-subtle);
  }
  .me-disclosure-tab:focus-visible {
    outline: none;
    background-image: var(--focus-line);
    background-position: left bottom;
    background-size: 100% 2px;
    background-repeat: no-repeat;
  }
  /* A 24 px hit area (WCAG 2.5.8) grown into the gutter on the left, away from
     the slider row the arrow belongs to. */
  .me-disclosure-tab::before {
    content: "";
    position: absolute;
    inset: calc((var(--slider-hit-size) - 24px) / 2) 0 calc((var(--slider-hit-size) - 24px) / 2)
      calc(var(--space-md) - 24px);
  }
  .me-disclosure-tab svg {
    width: 100%;
    height: 100%;
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-linejoin: round;
    stroke-width: 2;
    transition: transform var(--dur-base) var(--ease-out);
  }
  .me-disclosure.is-open .me-disclosure-tab svg {
    transform: rotate(90deg);
  }
  .me-disclosure-rows {
    display: none;
  }
  .me-disclosure-rows.is-open {
    display: block;
  }
  .me-disclosure-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3xs);
    margin-top: var(--space-3xs);
    margin-left: var(--space-2xs);
    --me-label-indent: calc(var(--me-disclosure-outer) + var(--space-2xs));
  }
  .me-disclosure-rows.is-open .me-disclosure-body {
    animation: disclosure-in var(--dur-base) var(--ease-out) both;
  }
  @keyframes disclosure-in {
    from {
      opacity: 0;
      transform: translateX(var(--space-2xs));
    }
    to {
      opacity: 1;
      transform: none;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .me-disclosure-rows.is-open .me-disclosure-body {
      animation: none;
    }
  }
</style>
