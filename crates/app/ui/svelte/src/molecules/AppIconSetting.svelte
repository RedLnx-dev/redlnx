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
  import AppIcon from '../atoms/AppIcon.svelte';
  import { invoke } from '../lib/settings-bridge.js';

  const VARIANTS = [
    ['dark', 'settings.appIconDark'],
    ['light', 'settings.appIconLight'],
    ['red', 'settings.appIconRed'],
  ];

  let { value = 'dark', onchange, label } = $props();
  let busy = $state(false);
  let error = $state('');

  async function pick(variant) {
    if (busy || variant === value) return;
    busy = true;
    error = '';
    try {
      await onchange?.(variant);
      await invoke('apply_app_icon', { variant });
    } catch (reason) {
      error = label('settings.appIconError', { error: String(reason) });
    } finally {
      busy = false;
    }
  }
</script>

<div class="setting-row">
  <div>
    <b>{label('settings.appIcon')}</b>
    {#if error}<small>{error}</small>{/if}
  </div>
  <div class="picker">
    <div class="choices" role="radiogroup" aria-label={label('settings.appIcon')}>
      {#each VARIANTS as [variant, key] (variant)}
        <button
          type="button"
          role="radio"
          aria-checked={value === variant}
          aria-label={label(key)}
          title={label(key)}
          class:selected={value === variant}
          disabled={busy}
          onclick={() => pick(variant)}
        >
          <AppIcon {variant} />
        </button>
      {/each}
    </div>
    <small class="credit">{label('settings.logoCredit')}</small>
  </div>
</div>

<style>
  .picker {
    display: grid;
    justify-items: end;
    gap: var(--space-2xs);
  }
  .choices {
    display: flex;
    gap: var(--space-xs);
  }
  button {
    width: 3rem;
    height: 3rem;
    padding: var(--space-3xs);
    border: 1px solid transparent;
    border-radius: var(--radius);
    background: transparent;
    cursor: pointer;
  }
  button:hover:not(:disabled) {
    border-color: var(--border-light);
  }
  button.selected {
    border-color: var(--primary);
  }
  button:disabled {
    cursor: default;
  }
  .credit {
    color: var(--text-muted);
    font-size: var(--fs-2xs);
  }
</style>
