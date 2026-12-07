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
  import JobIcon from '../atoms/JobIcon.svelte';
  import Tooltip from '../atoms/Tooltip.svelte';
  import { t } from '../lib/jobs-bridge.js';
  import { portal } from '../lib/portal.js';
  import { watchFloating } from '../lib/floating-layer.js';

  let {
    label,
    // JobIcon name: the job's key.
    icon = '',
    state: rowState = 'unavailable',
    stateLabel = null,
    info = null,
    done = null,
    total = null,
    percent = null,
    failed = 0,
    failedTitle = null,
    actions = [],
    // Retry of the failed items, offered inside the failed mark's popover.
    onretry = null,
    // When set, the name opens the job's own dialog.
    onopen = null,
  } = $props();

  const num = (value) => Number(value || 0).toLocaleString();
  // A finished stage says so in its label; a full bar would repeat it.
  const bar = $derived(percent !== null && rowState !== 'complete');

  // Failures stay a small mark beside the figures: a bold count alarms more than it informs.
  let failMark = $state(null);
  let failPop = $state(null);
  let failOpen = $state(false);
  const failText = $derived(failedTitle ?? t('jobs.failedCount', { count: num(failed) }));

  $effect(() => {
    if (!failOpen || !failMark || !failPop) return;
    const stop = watchFloating(failMark, failPop, 'bottom');
    const away = (event) => {
      if (!failMark?.contains(event.target) && !failPop?.contains(event.target)) failOpen = false;
    };
    window.addEventListener('pointerdown', away, true);
    return () => {
      stop?.();
      window.removeEventListener('pointerdown', away, true);
    };
  });

  function retry() {
    failOpen = false;
    onretry?.();
  }

  function closeOnEscape(event) {
    if (event.key !== 'Escape') return;
    event.stopPropagation();
    failOpen = false;
    failMark?.focus();
  }
</script>

<li class="status-row" data-state={rowState}>
  <div class="line">
    <!-- The job's glyph leads the row and carries its description. -->
    {#if info}
      <Tooltip text={info} delay={150}>
        <button class="glyph" type="button" aria-label={info}><JobIcon name={icon} /></button>
      </Tooltip>
    {:else}
      <span class="glyph" aria-hidden="true"><JobIcon name={icon} /></span>
    {/if}
    <span class="heading">
      {#if onopen}
        <button class="name open" type="button" onclick={onopen}>{label}</button>
      {:else}
        <span class="name">{label}</span>
      {/if}
      {#if stateLabel}<span class="state-label" title={stateLabel}>{stateLabel}</span>{/if}
    </span>
    <span class="figures">
      {#if total && !bar}<span class="count">{num(done)} / {num(total)}</span>{/if}
      {#if bar}
        <span class="pct">{percent}%</span>
        {#if total}<span class="count on-hover">{num(done)} / {num(total)}</span>{/if}
      {/if}
      {#if failed > 0}
        <button
          bind:this={failMark}
          class="info fail-mark"
          type="button"
          aria-label={failText}
          aria-expanded={failOpen}
          onclick={() => (failOpen = !failOpen)}
        >i</button>
      {/if}
    </span>
    {#each actions as action (action.id)}
      <Button variant="ghost" size="sm" disabled={action.disabled} onclick={action.onclick}>{action.label}</Button>
    {/each}
  </div>
  {#if bar}
    <progress value={percent} max="100" aria-label={label}></progress>
  {/if}
</li>

{#if failOpen && failed > 0}
  <div bind:this={failPop} class="fail-pop" role="dialog" aria-label={label} tabindex="-1" use:portal onkeydown={closeOnEscape}>
    <p>{failText}</p>
    {#if onretry}
      <Button variant="ghost" size="sm" onclick={retry}>{t('jobs.retryFailed')}</Button>
    {/if}
  </div>
{/if}

<style>
  .status-row {
    display: grid;
    gap: var(--space-xs);
    list-style: none;
  }

  .glyph {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-xl);
    height: var(--space-xl);
    padding: 0;
    color: var(--text-muted);
    background: var(--bg-input);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  button.glyph {
    cursor: help;
  }

  button.glyph:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .status-row[data-state='running'] .glyph {
    color: var(--primary);
    border-color: var(--primary-border);
  }

  .status-row[data-state='complete'] .glyph {
    background: transparent;
  }

  .status-row[data-state='complete'] .name {
    color: var(--text-muted);
  }

  .line {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
  }

  /* The state sits under the name, so a long one never pushes the figures around. */
  .heading {
    display: grid;
    flex: 1;
    min-width: 0;
    gap: var(--space-3xs);
    justify-items: start;
  }

  .name {
    max-width: 100%;
    min-width: 0;
    overflow: hidden;
    color: var(--text-bright);
    font-size: var(--fs-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name.open {
    padding: 0;
    background: transparent;
    border: 0;
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: pointer;
  }

  .name.open:hover,
  .name.open:focus-visible {
    color: var(--primary);
    outline: none;
    text-decoration: underline;
  }

  .state-label {
    max-width: 100%;
    overflow: hidden;
    color: var(--text-muted);
    font-size: var(--fs-2xs);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .info {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--space-md);
    height: var(--space-md);
    padding: 0;
    color: var(--text-muted);
    background: transparent;
    border: 1px solid var(--border-light);
    border-radius: 50%;
    font: 700 var(--fs-2xs) / 1 var(--sans);
    cursor: help;
  }

  .info:hover,
  .info:focus-visible {
    color: var(--primary);
    border-color: var(--primary-border);
    outline: none;
  }

  .figures {
    display: flex;
    flex: none;
    align-items: center;
    margin-left: auto;
    gap: var(--space-xs);
    color: var(--text-muted);
    font: var(--fs-2xs) / 1 var(--mono);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .fail-mark {
    width: var(--space-sm);
    height: var(--space-sm);
    font-size: var(--fs-4xs);
    cursor: pointer;
  }

  .fail-mark[aria-expanded='true'] {
    color: var(--primary);
    border-color: var(--primary-border);
  }

  .fail-pop {
    position: fixed;
    z-index: calc(var(--z-modal) + 1);
    top: 0;
    left: 0;
    display: grid;
    gap: var(--space-xs);
    justify-items: start;
    width: max-content;
    max-width: 18rem;
    padding: var(--space-xs) var(--space-sm);
    color: var(--text);
    background: var(--bg-input);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    box-shadow: var(--tooltip-shadow);
    font: var(--fs-xs) / 1.5 var(--mono);
  }

  .fail-pop p {
    margin: 0;
  }

  .pct {
    color: var(--text);
  }

  .on-hover,
  .status-row:hover .pct {
    display: none;
  }

  .status-row:hover .on-hover {
    display: inline;
  }

  /* Neutral fill: state is told by the label, a brand-red bar reads as an error.
     The figures sit beside the name, so the bar carries no text and stays thin. */
  /* Under the name, past the glyph column. */
  progress {
    display: block;
    width: calc(100% - var(--space-xl) - var(--space-sm));
    margin-left: calc(var(--space-xl) + var(--space-sm));
    height: var(--space-2xs);
    appearance: none;
    background: var(--bg-input);
    border: 0;
    border-radius: var(--radius-sm);
    overflow: hidden;
  }

  progress::-webkit-progress-bar {
    background: var(--bg-input);
  }

  progress::-webkit-progress-value {
    background: var(--border-light);
  }

  .status-row[data-state='running'] progress::-webkit-progress-value {
    background: var(--text-muted);
  }

  progress::-moz-progress-bar {
    background: var(--border-light);
  }
</style>
