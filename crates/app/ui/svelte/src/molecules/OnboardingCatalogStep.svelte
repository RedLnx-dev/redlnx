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
  import Input from '../atoms/Input.svelte';
  import ModelTaskIcon from '../atoms/ModelTaskIcon.svelte';
  import CatalogPlacementNote from './CatalogPlacementNote.svelte';
  import { listen } from '../lib/settings-bridge.js';

  // Step 3: create a new catalog (ready out of the box) or drop/pick an
  // existing .redlnxcatalog folder on the interactive dropzone beside it.
  let {
    tr,
    needsCatalog = true,
    activeName = '',
    activePath = '',
    missing = '',
    name = $bindable(''),
    parent = '',
    busy = false,
    riskyCatalog = '',
    riskyRefused = false,
    onchooseparent,
    onpickexisting,
    ondropexisting,
    onopenrisky,
    onclearrisky,
  } = $props();

  let dragging = $state(false);

  $effect(() => {
    if (!needsCatalog) return;
    let disposed = false;
    const unlisteners = [];
    const handlers = {
      'tauri://drag-enter': () => {
        if (!busy) dragging = true;
      },
      'tauri://drag-leave': () => {
        dragging = false;
      },
      'tauri://drag-drop': (event) => {
        dragging = false;
        if (busy) return;
        const paths = event?.payload?.paths || [];
        if (paths.length) ondropexisting?.(paths[0]);
      },
    };
    for (const [eventName, handler] of Object.entries(handlers)) {
      listen(eventName, handler).then((dispose) => {
        if (disposed) dispose();
        else unlisteners.push(dispose);
      });
    }
    return () => {
      disposed = true;
      unlisteners.forEach((dispose) => dispose());
    };
  });
</script>

<section class="catalog-step">
  <header class="hero">
    <h3 class="headline">{tr(missing ? 'settings.catalogNotFound' : 'wizard.catalogHeadline')}</h3>
    <p class="lead">{tr('wizard.catalogLead')}</p>
  </header>

  {#if !needsCatalog}
    <div class="card active-catalog">
      <span class="badge" aria-hidden="true"><ModelTaskIcon task="done" size={18} /></span>
      <div class="active-copy">
        <strong>{activeName}</strong>
        <span class="path">{activePath}</span>
      </div>
    </div>
  {:else}
    {#if missing}
      <div class="missing-banner" role="status">
        <span class="kicker">{tr('settings.catalogNotFound')}</span>
        <span class="path">{missing}</span>
      </div>
    {/if}

    <div class="grid">
      <div class="card create-card">
        <span class="kicker">{tr('wizard.catalogNewKicker')}</span>

        <div class="fields">
          <Input label={tr('settings.catalogName')} bind:value={name} disabled={busy} />

          <div class="field">
            <span class="field-label">{tr('settings.catalogLocation')}</span>
            <div class="location-row">
              <span class="location-path" title={parent}>{parent}</span>
              <Button variant="secondary" size="sm" disabled={busy} onclick={onchooseparent}>
                {tr('settings.catalogChooseLocation')}
              </Button>
            </div>
          </div>
        </div>

        <CatalogPlacementNote path={parent} {tr} />

        <p class="ssd-note">{tr('wizard.catalogFastDrive')}</p>
      </div>

      <div class="drop-column">
        <button
          type="button"
          class="drop-zone"
          class:dragging
          disabled={busy}
          onclick={onpickexisting}
        >
          <svg viewBox="0 0 16 16" width="32" height="32" aria-hidden="true">
            <path
              class="drop-arrow"
              d="M8 2.5v8M4.5 7 8 10.5 11.5 7"
              fill="none"
              stroke="currentColor"
              stroke-width="1.2"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
            <path
              d="M3 13.5h10"
              fill="none"
              stroke="currentColor"
              stroke-width="1.2"
              stroke-linecap="round"
            />
          </svg>
          <span class="drop-title">{tr(dragging ? 'wizard.catalogDropArmed' : 'wizard.catalogDropTitle')}</span>
          <span class="drop-hint">{tr('wizard.catalogDropHint')}</span>
        </button>

        {#if riskyCatalog}
          <div class="risky">
            <span class="path">{riskyCatalog}</span>
            <CatalogPlacementNote path={riskyCatalog} {tr} />
            <div class="risky-actions">
              {#if !riskyRefused}
                <Button variant="secondary" size="sm" disabled={busy} onclick={() => onopenrisky?.(riskyCatalog)}>
                  {tr('settings.catalogOpenAnyway')}
                </Button>
              {/if}
              <Button variant="ghost" size="sm" disabled={busy} onclick={onclearrisky}>
                {tr('common.cancel')}
              </Button>
            </div>
          </div>
        {/if}
      </div>
    </div>
  {/if}
</section>

<style>
  .catalog-step {
    box-sizing: border-box;
    display: grid;
    align-content: start;
    gap: var(--space-xl);
    width: min(100%, 64rem);
    margin: 0 auto;
    padding: var(--space-md) var(--space-md) var(--space-lg);
  }

  .hero {
    display: grid;
    gap: var(--space-sm);
  }

  .headline {
    margin: 0;
    color: var(--primary);
    font: 800 min(calc(var(--fs-xl) * 2.5 - 2px), 5.6vh) / 1 var(--sans);
    letter-spacing: var(--track-dense);
    text-transform: uppercase;
  }

  .lead {
    margin: 0;
    color: var(--text);
    font: var(--fs-md) / 1.55 var(--sans);
  }

  .kicker {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .missing-banner {
    display: grid;
    gap: var(--space-3xs);
    padding: var(--space-md);
    border: 1px solid var(--warning-border);
    border-radius: var(--radius-lg);
    background: var(--warning-bg);
  }

  .grid {
    display: grid;
    grid-template-columns: minmax(0, 1.35fr) minmax(0, 1fr);
    gap: var(--space-lg);
    align-items: stretch;
  }

  .card {
    box-sizing: border-box;
    display: grid;
    align-content: start;
    gap: var(--space-md);
    padding: var(--space-lg);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--panel-glow), var(--bg-subtle);
  }

  .active-catalog {
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    max-width: 44rem;
  }

  .active-copy {
    display: grid;
    gap: var(--space-3xs);
    min-width: 0;
  }

  .active-copy strong {
    color: var(--text-bright);
    font: 600 var(--fs-md) / 1.3 var(--sans);
  }

  .badge {
    display: inline-grid;
    place-items: center;
    width: 2.25rem;
    height: 2.25rem;
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--surface-glint-strong);
    color: var(--text-bright);
  }

  .fields {
    display: grid;
    gap: var(--space-md);
  }

  .field {
    display: grid;
    gap: var(--space-2xs);
  }

  .field-label {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1.2 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
  }

  .location-row {
    display: flex;
    align-items: center;
    gap: var(--space-sm);
    min-width: 0;
    padding: var(--space-xs) var(--space-xs) var(--space-xs) var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-input);
  }

  .location-path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    font: var(--fs-xs) / 1.4 var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .path {
    margin: 0;
    overflow-wrap: anywhere;
    color: var(--text-muted);
    font: var(--fs-xs) / 1.45 var(--mono);
  }

  .ssd-note {
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-xs) / 1.55 var(--sans);
  }

  /* ── Console / Train dropzone style for opening an existing catalog ───── */
  .drop-column {
    display: flex;
    flex-direction: column;
    gap: var(--space-sm);
    min-width: 0;
  }

  .drop-zone {
    box-sizing: border-box;
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    width: 100%;
    min-height: calc(var(--space-xl) * 6);
    padding: var(--space-xl) var(--space-lg);
    border: 2px dashed var(--border-light);
    border-radius: var(--radius-lg);
    background: transparent;
    color: var(--text-muted);
    font-family: var(--sans);
    font-weight: 400;
    text-align: center;
    text-transform: none;
    letter-spacing: normal;
    cursor: pointer;
    transition:
      color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover),
      background-color var(--dur-fast) var(--ease-hover);
  }

  .drop-zone:hover:not(:disabled),
  .drop-zone:focus-visible {
    outline: none;
    border-color: var(--text-muted);
    background: var(--surface-hover);
    color: var(--text-bright);
  }

  .drop-zone:focus-visible {
    box-shadow: var(--focus-ring);
  }

  .drop-zone.dragging {
    border-style: solid;
    border-color: var(--primary);
    background: var(--primary-bg);
    color: var(--primary);
  }

  .drop-zone:hover:not(:disabled) .drop-arrow,
  .drop-zone:focus-visible .drop-arrow,
  .drop-zone.dragging .drop-arrow {
    animation: catalog-drop-bob 700ms var(--ease-loop) var(--loop) alternate;
  }

  .drop-title {
    color: var(--text-bright);
    font: 700 var(--fs-sm) / 1.3 var(--mono);
    letter-spacing: var(--track-caps);
    text-transform: uppercase;
  }

  .drop-zone.dragging .drop-title {
    color: var(--primary);
  }

  .drop-hint {
    max-width: 28ch;
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--sans);
  }

  .risky {
    display: grid;
    gap: var(--space-xs);
    padding: var(--space-md);
    border: 1px solid var(--border-light);
    border-radius: var(--radius-lg);
    background: var(--bg-subtle);
  }

  .risky-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-xs);
    margin-top: var(--space-2xs);
  }

  @keyframes catalog-drop-bob {
    from {
      transform: translateY(-2px);
    }
    to {
      transform: translateY(2px);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .drop-zone .drop-arrow {
      animation: none;
    }
    .drop-zone {
      transition: none;
    }
  }

  @media (max-width: 64rem) {
    .grid {
      grid-template-columns: 1fr;
    }
    .drop-zone {
      min-height: calc(var(--space-xl) * 4.5);
    }
  }
</style>
