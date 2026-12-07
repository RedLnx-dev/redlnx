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
  import Button from './atoms/Button.svelte';
  let { tabs, active, onselect } = $props();
</script>

<div class="scope-tabs" role="tablist">
  {#each tabs as tab (tab.key)}
    <Button
      type="button"
      variant={active === tab.key ? 'primary' : 'ghost'}
      size="sm"
      role="tab"
      aria-selected={active === tab.key}
      aria-label={tab.label}
      title={tab.label}
      onclick={() => onselect(tab.key)}
    >
      <svg viewBox="0 0 18 18" aria-hidden="true">
        {#if tab.key === 'overlay'}
          <path d="M2 13c2-6 4-6 6 0M6 13c2-9 4-9 6 0M10 13c2-5 4-5 6 0" />
        {:else if tab.key === 'luma'}
          <path d="M2 13h14M3 12c2-1 2-7 5-7s3 6 7 7" />
        {:else if tab.key === 'channels'}
          <path d="M2 4h9M2 9h14M2 14h6" />
        {:else if tab.key === 'waveform'}
          <path d="M1.5 11c1.5 0 1.5-5 3-5s1.5 7 3 7 1.5-9 3-9 1.5 8 3 8 1.5-4 3-4" />
        {:else if tab.key === 'parade'}
          <path d="M2.5 14V8l2-3 2 5v4M7 14V6l2 3 2-5v10M11.5 14V9l2-3 2 4v4" />
        {:else if tab.key === 'cloud'}
          <ellipse cx="9" cy="13.5" rx="6.5" ry="2.5" />
          <path d="M6 9.5h.01M8.5 6h.01M11 8h.01M9.5 10.5h.01M7.5 3.5h.01M12.5 5h.01" stroke-width="2.4" />
        {:else if tab.key === 'relief'}
          <path d="M1.5 11.5 5 9l3 1.5L12 4l4.5 4.5M1.5 11.5 9 15l7.5-6.5M5 9l4 6M12 4l-3 11" />
        {:else}
          <circle cx="9" cy="9" r="6" /><path d="M9 1.5v15M1.5 9h15M5 5l8 8" />
        {/if}
      </svg>
      <span>{tab.label}</span>
    </Button>
  {/each}
</div>

<style>
  .scope-tabs {
    display: flex;
    gap: 0;
    min-width: 0;
  }
  .scope-tabs :global(.kit-btn) {
    --kit-corners: none;
    position: relative;
    display: flex;
    flex: 1 1 auto;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3xs);
    min-width: 0;
    padding: var(--space-xs) var(--space-3xs);
    overflow: hidden;
    color: var(--text-muted);
    background: transparent;
    border: 0;
    border-radius: 0;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover);
  }
  .scope-tabs :global(.kit-btn.primary) {
    color: var(--primary);
  }
  .scope-tabs :global(.kit-btn:not(:disabled):hover) {
    background: var(--bg-subtle);
    color: var(--text-bright);
  }
  .scope-tabs :global(.kit-btn.primary:not(:disabled):hover) {
    background: var(--bg-subtle);
    color: var(--primary);
  }
  svg {
    width: var(--space-md);
    height: var(--space-md);
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  span {
    max-width: 100%;
    overflow: hidden;
    font: 600 var(--fs-2xs) / 1 var(--mono);
    text-overflow: ellipsis;
    text-transform: uppercase;
    white-space: nowrap;
  }
</style>
