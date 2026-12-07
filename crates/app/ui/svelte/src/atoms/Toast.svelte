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
  // Toast atom: a compact card (icon, title over message, action). Presentation
  // only: the container decides when it shows and what the action does. `tone`
  // picks the accent (success/error/warning/info) from a token map. Positioning
  // is the host's, via `fixed`, so a story can render it inline. A
  // `dismissLabel` adds the close for a toast that stays until dismissed;
  // `countLabel` says how many times the same toast came.
  import CloseButton from './CloseButton.svelte';

  let {
    tone = 'success',
    title,
    message,
    countLabel = '',
    action,
    onaction,
    dismissLabel = '',
    ondismiss,
    fixed = true,
  } = $props();
</script>

<aside class="kit-toast {tone}" class:fixed role="status" aria-live="polite">
  <svg class="kit-toast-icon" viewBox="0 0 16 16" aria-hidden="true">
    {#if tone === 'success'}
      <circle cx="8" cy="8" r="6.5" /><path d="M5 8.2 7 10.2 11 6" />
    {:else if tone === 'error'}
      <circle cx="8" cy="8" r="6.5" /><path d="M5.8 5.8l4.4 4.4M10.2 5.8l-4.4 4.4" />
    {:else if tone === 'warning'}
      <path d="M8 2 14.5 13.5h-13z" /><path d="M8 6.5v3.2M8 11.6v.1" />
    {:else}
      <circle cx="8" cy="8" r="6.5" /><path d="M8 7.2v4M8 4.8v.1" />
    {/if}
  </svg>
  <div class="kit-toast-body">
    {#if title || countLabel}
      <strong class="kit-toast-title">{title}{#if countLabel}<span class="kit-toast-count">{countLabel}</span>{/if}</strong>
    {/if}
    {#if message}<span class="kit-toast-msg">{message}</span>{/if}
  </div>
  {#if action}
    <button type="button" class="kit-toast-action" onclick={onaction}>{action}</button>
  {/if}
  {#if dismissLabel}<CloseButton label={dismissLabel} onclick={ondismiss} />{/if}
</aside>

<style>
  .kit-toast {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    width: min(22rem, calc(100vw - var(--space-xl)));
    padding: var(--space-sm);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-elevated);
    box-shadow: 0 var(--space-2xs) var(--space-md) color-mix(in srgb, var(--shadow-ink) 45%, transparent);
    color: var(--text);
    font-family: var(--mono);
  }

  .kit-toast.fixed {
    position: fixed;
    right: var(--space-md);
    bottom: var(--space-3xl);
    z-index: var(--z-toast);
  }

  .kit-toast-icon {
    flex: none;
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: var(--toast-accent);
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .kit-toast-body {
    display: grid;
    flex: 1;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .kit-toast-title {
    color: var(--text-bright);
    font: 700 var(--fs-xs) / 1.3 var(--mono);
  }

  .kit-toast-count {
    margin-inline-start: var(--space-2xs);
    color: var(--toast-accent);
    font-variant-numeric: tabular-nums;
  }

  .kit-toast-msg {
    overflow-wrap: anywhere;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.4 var(--mono);
  }

  .kit-toast-action {
    flex: none;
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-bright);
    font: 700 var(--fs-2xs) / 1.2 var(--mono);
    text-transform: uppercase;
    cursor: pointer;
  }

  .kit-toast-action:hover,
  .kit-toast-action:focus-visible {
    border-color: var(--toast-accent);
    color: var(--toast-accent);
    outline: none;
  }

  /* tone maps to the accent token (the single point of variant divergence) */
  .kit-toast.success {
    --toast-accent: var(--success);
  }
  .kit-toast.error {
    --toast-accent: var(--error);
  }
  .kit-toast.warning {
    --toast-accent: var(--warning);
  }
  .kit-toast.info {
    --toast-accent: var(--primary);
  }
</style>
