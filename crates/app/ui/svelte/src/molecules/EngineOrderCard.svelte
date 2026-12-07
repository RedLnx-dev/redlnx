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

  let {
    card,
    position,
    busy = false,
    dragging = false,
    offsetY = 0,
    label,
    onsetup,
    onprefer,
    onmove,
    ongrab,
    ondragmove,
    oncommit,
    oncancel,
  } = $props();

  let open = $state(false);

  const KEY_STEPS = {
    ArrowLeft: -1,
    ArrowUp: -1,
    ArrowRight: 1,
    ArrowDown: 1,
  };

  function moveWithKeyboard(event) {
    const delta = KEY_STEPS[event.key];
    if (!delta) return;
    event.preventDefault();
    onmove?.(delta);
  }

  function releaseCapture(event) {
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  }

  function grab(event) {
    if (busy || event.button !== 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    event.currentTarget.focus();
    ongrab?.(event.clientY);
  }

  function track(event) {
    if (!dragging) return;
    ondragmove?.(event.clientY);
  }

  function release(event) {
    if (!dragging) return;
    oncommit?.();
    releaseCapture(event);
  }

  function abort(event) {
    if (!dragging) return;
    oncancel?.();
    releaseCapture(event);
  }

  const title = $derived(label(`engine.${card.engine.replace(/-(\w)/g, (_, c) => c.toUpperCase())}Title`));
  const about = $derived(label(`engine.${card.engine.replace(/-(\w)/g, (_, c) => c.toUpperCase())}About`));
  const reasons = $derived([card.status.reason, card.plugin?.status.reason].filter(Boolean));
</script>

{#snippet statusLine(name, status)}
  <small><i class:ready={status.ready} class:standby={status.tone === 'installed'} class:rejected={status.tone === 'rejected' || status.tone === 'damaged'}></i>{name}, {status.label}</small>
{/snippet}

<article
  class="engine-row"
  class:active={card.isPreferred}
  class:is-dragging={dragging}
  role="listitem"
  data-engine={card.engine}
  style={dragging ? `--drag-y: ${offsetY}px` : ''}
>
  <div class="row-head">
    {#if card.isCpu}
      <span class="drag-handle locked" aria-label={label('settings.engineOrderLocked')}>
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M5 7V5a3 3 0 0 1 6 0v2M4 7h8v6H4z" />
        </svg>
      </span>
    {:else}
      <button
        type="button"
        class="drag-handle"
        disabled={busy}
        aria-label={label('settings.engineOrderHandle', { name: card.provider })}
        aria-keyshortcuts="ArrowUp ArrowDown ArrowLeft ArrowRight"
        onkeydown={moveWithKeyboard}
        onpointerdown={grab}
        onpointermove={track}
        onpointerup={release}
        onpointercancel={abort}
        onlostpointercapture={abort}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M5 3h1M10 3h1M5 8h1M10 8h1M5 13h1M10 13h1" />
        </svg>
      </button>
    {/if}
    <span class="order-label">
      {card.isCpu ? label('settings.engineSafetyNet') : label('settings.enginePriority', { position })}
    </span>
    <div class="row-main">
      <b>{title}</b>
      <div class="lines">
        {@render statusLine(card.provider, card.status)}
        {#if card.plugin}
          {@render statusLine(card.plugin.name, card.plugin.status)}
        {/if}
      </div>
    </div>
    <div class="row-action">
      {#if !card.isCpu}
        {#if card.isPreferred}
          <Button size="sm" selected aria-current="true">{label('settings.engineSelected')}</Button>
        {:else if card.status.selectable}
          <Button size="sm" disabled={busy} onclick={onprefer}>{label('engine.use')}</Button>
        {/if}
      {/if}
    </div>
    <button
      type="button"
      class="row-toggle"
      aria-expanded={open}
      aria-label={label('settings.engineDetails', { name: title })}
      onclick={() => (open = !open)}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 6l4 4 4-4" /></svg>
    </button>
  </div>
  {#if open}
    <div class="row-body">
      <p class="about">{about}</p>
      {#each reasons as reason (reason)}
        <p class="reason">{label('settings.runtimeRejectReason', { reason })}</p>
      {/each}
      {#if card.runs.length}
        <dl class="runs">
          {#each card.runs as row (row.consumer + row.provider)}
            <dt>{row.consumer}</dt><dd>{row.provider}</dd>
          {/each}
        </dl>
      {:else}
        <p class="none">{label('engine.noModelRunYet')}</p>
      {/if}
      {#if card.canSetup}
        <div><Button size="sm" onclick={onsetup}>{label('settings.runtimeManage')}</Button></div>
      {/if}
    </div>
  {/if}
</article>

<style>
  .engine-row {
    min-width: 0;
    background: var(--bg-input);
    border: 1px solid var(--border);
    transition: border-color var(--dur-fast) var(--ease-hover);
  }
  .engine-row.active { border-color: var(--success); }
  .engine-row.is-dragging {
    position: relative;
    z-index: 1;
    opacity: 0.9;
    border-color: var(--primary);
    transform: translateY(var(--drag-y, 0));
  }
  .row-head {
    display: grid;
    grid-template-columns: auto 6.5rem minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-sm);
    padding: var(--space-xs) var(--space-sm);
  }
  .drag-handle, .row-toggle {
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    color: var(--text-muted);
    background: transparent;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  button.drag-handle { cursor: grab; touch-action: none; }
  button.drag-handle:active { cursor: grabbing; }
  .drag-handle.locked { cursor: default; }
  .drag-handle svg, .row-toggle svg {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .row-toggle { cursor: pointer; }
  .row-toggle svg { transition: transform var(--dur-fast) var(--ease-out); }
  .row-toggle[aria-expanded="true"] svg { transform: rotate(180deg); }
  .row-toggle:hover, button.drag-handle:hover { color: var(--text-bright); border-color: var(--border-light); }
  .order-label { color: var(--text-muted); font: 700 var(--fs-2xs) / 1 var(--mono); letter-spacing: var(--track-snug); text-transform: uppercase; }
  .row-main { display: grid; gap: var(--space-3xs); min-width: 0; }
  .row-main b { color: var(--text-bright); font-size: var(--fs-sm); }
  .lines { display: flex; flex-wrap: wrap; gap: var(--space-3xs) var(--space-md); }
  small { display: flex; align-items: center; gap: var(--space-3xs); color: var(--text-muted); font-size: var(--fs-2xs); }
  small i { width: var(--space-2xs); height: var(--space-2xs); background: var(--warning); border-radius: var(--radius-pill); }
  small i.ready { background: var(--success); }
  small i.standby { background: var(--text-muted); }
  small i.rejected { background: var(--error); }
  .row-action { display: flex; justify-content: flex-end; min-width: 7rem; }
  .row-body {
    display: grid;
    gap: var(--space-sm);
    padding: var(--space-sm) var(--space-sm) var(--space-md);
    border-top: 1px solid var(--border);
  }
  .reason, .none { margin: 0; color: var(--text-muted); font-size: var(--fs-xs); }
  .about { max-width: 72ch; margin: 0; color: var(--text); font-size: var(--fs-sm); line-height: 1.5; }
  .runs {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: var(--space-3xs) var(--space-lg);
    margin: 0;
    font: var(--fs-xs) / 1.4 var(--mono);
  }
  .runs dt { color: var(--text-muted); }
  .runs dd { margin: 0; color: var(--text-bright); }
</style>
