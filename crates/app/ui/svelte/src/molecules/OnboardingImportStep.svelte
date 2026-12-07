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
  import ModelTaskIcon from '../atoms/ModelTaskIcon.svelte';
  import Spinner from '../atoms/Spinner.svelte';
  import { listen } from '../lib/onboarding-bridge.js';

  // Step 5 (Import path): two equal interactive dropzones side by side --
  // photo folders in place on the left, a catalog from another program (.lrcat
  // today) on the right -- plus quiet preset and memory-card actions below.
  let {
    tr,
    busy = '',
    catalogBusy = false,
    folderProgress = null,
    added = null,
    outcomes = [],
    catalogResult = '',
    error = '',
    onfolders,
    ondropfolders,
    oncatalog,
    ondropcatalog,
    onpresets,
    ondroppresets,
    oncard,
  } = $props();

  let dragZone = $state('');
  const anyBusy = $derived(Boolean(busy) || catalogBusy);

  function zoneAt(position) {
    if (!position) return '';
    const scale = window.devicePixelRatio || 1;
    return (
      document
        .elementFromPoint(position.x / scale, position.y / scale)
        ?.closest?.('[data-drop-zone]')
        ?.getAttribute('data-drop-zone') || ''
    );
  }

  $effect(() => {
    let disposed = false;
    const unlisteners = [];
    const handlers = {
      'tauri://drag-enter': (event) => {
        if (anyBusy) return;
        const paths = event?.payload?.paths || [];
        if (paths.some((path) => /\.lrcat$/i.test(path))) {
          dragZone = 'catalog';
          return;
        }
        dragZone = zoneAt(event?.payload?.position) || 'folders';
      },
      'tauri://drag-over': (event) => {
        if (anyBusy) return;
        const hit = zoneAt(event?.payload?.position);
        if (hit) dragZone = hit;
      },
      'tauri://drag-leave': () => {
        dragZone = '';
      },
      'tauri://drag-drop': (event) => {
        dragZone = '';
        if (anyBusy) return;
        const paths = event?.payload?.paths || [];
        if (!paths.length) return;
        const lrcat = paths.find((path) => /\.lrcat$/i.test(path));
        if (lrcat) {
          ondropcatalog?.(lrcat);
          return;
        }
        const presets = paths.filter((path) => /\.(xmp|lrtemplate)$/i.test(path));
        if (presets.length && presets.length === paths.length) {
          ondroppresets?.(presets);
          return;
        }
        ondropfolders?.(paths);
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

<section class="import-step">
  <header class="hero">
    <h3 class="headline">{tr('wizard.importHeadline')}</h3>
    <p class="lead">{tr('wizard.importLead')}</p>
  </header>

  <div class="grid">
    <button
      type="button"
      class="drop-zone"
      class:dragging={dragZone === 'folders'}
      data-drop-zone="folders"
      disabled={anyBusy}
      onclick={onfolders}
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
      <span class="drop-title">
        {tr(dragZone === 'folders' ? 'wizard.importFoldersDropArmed' : 'wizard.importFoldersDropTitle')}
      </span>
      <span class="drop-hint">{tr('wizard.importFoldersDropHint')}</span>
      {#if busy === 'folders'}
        <span class="status" role="status">
          <Spinner size="var(--space-sm)" label={tr('wizard.importFoldersAdding')} />
          {folderProgress?.total
            ? tr('wizard.importFoldersReading', { done: folderProgress.done ?? 0, total: folderProgress.total })
            : tr('wizard.importFoldersAdding')}
        </span>
      {:else if added !== null}
        <span class="status done">
          <ModelTaskIcon task="done" size={14} />
          {tr('wizard.photosAdded', { count: added })}
        </span>
      {/if}
    </button>

    <button
      type="button"
      class="drop-zone"
      class:dragging={dragZone === 'catalog'}
      data-drop-zone="catalog"
      disabled={anyBusy}
      onclick={oncatalog}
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
      <span class="drop-title">
        {tr(dragZone === 'catalog' ? 'wizard.importCatalogDropArmed' : 'wizard.importCatalogDropTitle')}
      </span>
      <span class="drop-hint">{tr('wizard.importCatalogDropHint')}</span>
      <span class="drop-meta">{tr('wizard.importCatalogFuture')}</span>
      {#if catalogBusy}
        <span class="status" role="status">
          <Spinner size="var(--space-sm)" label={tr('wizard.importCatalogReading')} />
          {tr('wizard.importCatalogReading')}
        </span>
      {:else if catalogResult}
        <span class="status done">
          <ModelTaskIcon task="done" size={14} />
          {catalogResult}
        </span>
      {/if}
    </button>
  </div>

  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if outcomes.length}
    <ul class="outcomes">
      {#each outcomes as outcome (outcome.file)}
        <li class={outcome.status}>
          {outcome.file}: {tr(`wizard.importOutcome_${outcome.status}`)}
        </li>
      {/each}
    </ul>
  {/if}

  <div class="extras">
    <span class="foot">{tr('wizard.importFoot')}</span>
    <div class="extra-actions">
      <Button variant="ghost" size="sm" disabled={anyBusy} onclick={onpresets}>
        {busy === 'presets' ? tr('wizard.importing') : tr('wizard.importPresetsAction')}
      </Button>
      <Button variant="ghost" size="sm" disabled={anyBusy} onclick={oncard}>
        {tr('wizard.importCardAction')}
      </Button>
    </div>
  </div>
</section>

<style>
  .import-step {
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

  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-lg);
    align-items: stretch;
  }

  .drop-zone {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-sm);
    width: 100%;
    min-height: calc(var(--space-xl) * 8);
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

  .drop-zone:disabled {
    cursor: default;
    opacity: 0.7;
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
    animation: import-drop-bob 700ms var(--ease-loop) var(--loop) alternate;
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
    max-width: 30ch;
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--sans);
  }

  .drop-meta {
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.4 var(--mono);
    opacity: 0.8;
  }

  .status {
    display: inline-flex;
    align-items: center;
    gap: var(--space-xs);
    margin-top: var(--space-xs);
    padding: var(--space-2xs) var(--space-sm);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-subtle);
    color: var(--text-bright);
    font: var(--fs-xs) / 1.3 var(--mono);
  }

  .error {
    margin: 0;
    color: var(--error);
    font: var(--fs-xs) / 1.5 var(--mono);
  }

  .outcomes {
    display: grid;
    gap: var(--space-3xs);
    margin: 0;
    padding: var(--space-sm) var(--space-md);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg-subtle);
    list-style: none;
  }

  .outcomes li {
    color: var(--text-bright);
    font: var(--fs-xs) / 1.4 var(--mono);
    overflow-wrap: anywhere;
  }

  .outcomes li.duplicate {
    color: var(--text-muted);
  }

  .outcomes li.error {
    color: var(--error);
  }

  .extras {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-sm);
    padding-top: var(--space-md);
    border-top: 1px solid var(--border);
  }

  .foot {
    color: var(--text-muted);
    font: var(--fs-xs) / 1.5 var(--sans);
  }

  .extra-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-xs);
  }

  @keyframes import-drop-bob {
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

  @media (max-width: 54rem) {
    .grid {
      grid-template-columns: 1fr;
    }
    .drop-zone {
      min-height: calc(var(--space-xl) * 5.5);
    }
  }
</style>
