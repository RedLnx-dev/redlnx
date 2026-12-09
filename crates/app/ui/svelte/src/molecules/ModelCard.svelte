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
  // One model, the same card whether it is on disk or not: what it does (icon,
  // name), then either its weight and a Download, or "Installed" with its
  // footprint, verify and remove actions.
  import Button from '../atoms/Button.svelte';
  import MenuIcon from '../atoms/MenuIcon.svelte';
  import ModelTaskIcon from '../atoms/ModelTaskIcon.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import { formatBytes } from '../lib/format-bytes.js';

  let {
    task,
    name,
    status = '',
    error = '',
    ready = false,
    bytes = null,
    busy = false,
    disabled = false,
    removable = false,
    removeDisabled = false,
    labels,
    license = '',
    onaction = null,
    onremove = null,
  } = $props();

  let verifying = $state(false);
  let verified = $state(false);
  let verifiedTimer = null;

  async function verify() {
    if (verifying || busy || disabled) return;
    verifying = true;
    verified = false;
    try {
      await onaction?.();
      verified = ready;
      clearTimeout(verifiedTimer);
      verifiedTimer = setTimeout(() => (verified = false), 3000);
    } finally {
      verifying = false;
    }
  }

  $effect(() => () => clearTimeout(verifiedTimer));
</script>

<div class="model-card" class:missing={!ready} class:failed={Boolean(error)}>
  <div class="model-head">
    <span class="model-icon"><ModelTaskIcon {task} size={16} /></span>
    <b>{name}</b>
  </div>
  {#if license}<small class="model-license">{license}</small>{/if}
  {#if status}<small>{status}</small>{/if}
  {#if error}<small class="model-error">{error}</small>{/if}
  <div class="model-foot">
    {#if ready}
      {@const installedText = bytes ? `${labels.installed} · ${formatBytes(bytes)}` : labels.installed}
      <small class="model-meta" title={installedText}>{installedText}</small>
      <div class="model-foot-actions">
        {#if onaction}
          <button
            type="button"
            class="model-icon-btn model-verify"
            class:done={verified}
            disabled={busy || disabled}
            aria-label={labels.verify}
            title={labels.verify}
            onclick={verify}
          >
            {#if verifying}
              <Spinner size="12px" label={labels.verify} />
            {:else if verified}
              <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8.5l3 3 6-7" /></svg>
            {:else}
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M8 1.8l5 1.9v3.8c0 3.1-2.1 5.7-5 6.7-2.9-1-5-3.6-5-6.7V3.7z" />
                <path d="M5.8 8l1.6 1.6 3-3.2" />
              </svg>
            {/if}
          </button>
        {/if}
        {#if removable && onremove}
          <button
            type="button"
            class="model-icon-btn model-remove"
            disabled={busy || removeDisabled}
            aria-label={labels.remove}
            title={labels.remove}
            onclick={() => onremove?.()}
          >
            <MenuIcon name="remove" size={14} />
          </button>
        {/if}
      </div>
    {:else}
      {#if bytes}<small class="model-meta">{formatBytes(bytes)}</small>{:else}<span></span>{/if}
      <div class="model-foot-actions">
        {#if removable && onremove}
          <button
            type="button"
            class="model-icon-btn model-remove"
            disabled={busy || removeDisabled}
            aria-label={labels.remove}
            title={labels.remove}
            onclick={() => onremove?.()}
          >
            <MenuIcon name="remove" size={14} />
          </button>
        {/if}
        {#if onaction}
          <Button variant="primary" size="sm" disabled={busy || disabled} onclick={() => onaction?.()}>{labels.download}</Button>
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .model-card {
    display: grid;
    grid-template-rows: auto auto 1fr auto;
    gap: var(--space-3xs);
    min-width: 0;
    padding: var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
  }
  .model-license {
    color: var(--text-muted);
    font: 500 var(--fs-3xs) / 1.3 var(--mono);
  }
  .model-card.missing {
    border-style: dashed;
  }
  .model-card.failed {
    border-color: var(--error);
  }
  .model-head {
    display: flex;
    align-items: center;
    gap: var(--space-2xs);
    min-width: 0;
  }
  .model-icon {
    color: var(--text-muted);
  }
  .model-card:not(.missing) .model-icon {
    color: var(--text);
  }
  b {
    min-width: 0;
    overflow: hidden;
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.3 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.4 var(--mono);
  }
  .model-error {
    color: var(--error);
  }
  .model-foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-xs);
    min-width: 0;
    min-height: 24px;
    margin-top: var(--space-xs);
  }
  .model-meta {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .model-foot-actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--space-2xs);
  }
  .model-icon-btn {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
  }
  .model-verify {
    border-color: var(--success-border);
    background: var(--success-bg);
    color: var(--success);
  }
  .model-verify:hover:not(:disabled),
  .model-verify.done {
    border-color: var(--success);
    color: var(--success);
  }
  .model-remove {
    border-color: var(--error-border);
    background: var(--error-bg);
    color: var(--error);
  }
  .model-remove:hover:not(:disabled) {
    border-color: var(--error);
    color: var(--error);
  }
  .model-icon-btn:disabled {
    cursor: not-allowed;
    opacity: 0.5;
  }
  .model-verify svg {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
