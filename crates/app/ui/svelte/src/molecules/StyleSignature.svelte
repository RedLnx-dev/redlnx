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
  import StatBar from '../atoms/StatBar.svelte';
  import { computeToneBars, t } from '../lib/styles-bridge.js';
  import { styleLayers } from '../lib/style-panel.js';

  let { style = null, provenance = '' } = $props();

  const bars = $derived(style ? computeToneBars(style.adjustment_preview || {}) : []);
  const layers = $derived(styleLayers(style));

  const layerLabel = (row) => {
    if (row.id === 'look') return t('manualEdit.stylePacks.layerLook', { count: row.count });
    if (row.id === 'masks') return t('manualEdit.stylePacks.layerMasks');
    return t('manualEdit.stylePacks.layerLevers', { count: row.count });
  };
</script>

{#if style}
  {#key style.id}
    <section class="signature" aria-label={t('manualEdit.stylePacks.signature')}>
      <header>
        <strong>{style.name}</strong>
        {#if provenance}<span>{provenance}</span>{/if}
      </header>
      <p class="signature-layers">
        {#if layers.length}
          {#each layers as row, index (row.id)}
            {#if index}<i aria-hidden="true">,</i>{/if}<span>{layerLabel(row)}</span>
          {/each}
        {:else}
          <span>{t('manualEdit.stylePacks.layerNone')}</span>
        {/if}
      </p>
      <div class="signature-bars">
        {#each bars as bar, index (bar.key)}
          <span style:--row={index}>
            <StatBar variant="bar" dense label={bar.code} value={(bar.level - 50) * 2} format={() => bar.value} />
          </span>
        {/each}
      </div>
    </section>
  {/key}
{/if}

<style>
  .signature {
    display: grid;
    gap: var(--space-2xs);
    padding: var(--space-xs);
    background: var(--bg-subtle);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .signature header {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-2xs);
    min-width: 0;
  }
  .signature header strong {
    color: var(--text-bright);
    font-size: var(--fs-xs);
    overflow-wrap: anywhere;
  }
  .signature header span {
    color: var(--text-muted);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-tight);
    text-transform: uppercase;
  }
  .signature-layers {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3xs);
    margin: 0;
    color: var(--text-muted);
    font: var(--fs-2xs) / 1.3 var(--mono);
  }
  .signature-layers i {
    font-style: normal;
    color: var(--border-light);
  }
  .signature-bars {
    display: grid;
    gap: var(--space-3xs);
  }
  .signature-bars > span {
    display: block;
    transform-origin: left center;
    animation: signature-sweep var(--dur-base) var(--ease-out) backwards;
    animation-delay: calc(var(--row) * var(--stagger));
  }

  @keyframes signature-sweep {
    from {
      opacity: 0;
      transform: scaleX(0.82);
    }
  }
</style>
