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
  import Button from '../atoms/Button.svelte';

  // One line of the catalog's health: what it is, where it stands, and the
  // one or two things to do about it. `percent` draws a bar only while
  // there is progress to show.
  let { label, value = '', percent = null, detail = '', error = '', actions = [] } = $props();
</script>

<div class="status-row" class:compact={!value}>
  <span class="label">{label}</span>
  {#if value}<span class="value" title={detail || undefined}>{value}</span>{/if}
  <span class="actions">
    {#each actions as action (action.label)}
      <Button variant={action.variant ?? 'secondary'} size="sm" disabled={action.disabled} onclick={action.onclick}>
        {action.label}
      </Button>
    {/each}
  </span>
  {#if percent !== null}
    <span class="track" role="progressbar" aria-label={label} aria-valuenow={Math.round(percent)}>
      <i style:width={`${Math.min(100, Math.max(0, percent))}%`}></i>
    </span>
  {/if}
  {#if error}<span class="error">{error}</span>{/if}
</div>

<style>
  .status-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    column-gap: var(--space-sm);
    row-gap: var(--space-3xs);
    padding: var(--space-xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
    font-family: var(--mono);
  }

  .label {
    grid-column: 1;
    color: var(--text-bright);
    font: 600 var(--fs-xs) / 1.3 var(--mono);
  }

  .value {
    grid-column: 1;
    color: var(--text-muted);
    font: 500 var(--fs-2xs) / 1.3 var(--mono);
    font-variant-numeric: tabular-nums;
  }

  .actions {
    display: flex;
    grid-column: 2;
    grid-row: 1 / span 2;
    gap: var(--space-3xs);
  }

  .status-row.compact .actions {
    grid-row: 1;
  }

  .track,
  .error {
    grid-column: 1 / -1;
  }

  .track {
    height: 2px;
    margin-top: var(--space-3xs);
    overflow: hidden;
    border-radius: var(--radius-pill);
    background: var(--border);
  }

  .track i {
    display: block;
    height: 100%;
    background: var(--primary);
    transition: width var(--dur-base) var(--ease-in-out);
  }

  .error {
    color: var(--error);
    font-size: var(--fs-2xs);
  }
</style>
