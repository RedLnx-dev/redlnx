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
  import { manualEdit, manualEditStore } from '../lib/store-bridge.js';
  import { libraryPreviewLarge } from '../lib/library-bridge.js';
  import { fallbackBaseline } from '../../features/manual-edit/compare-fallback.js';
  import { t } from '../lib/i18n.js';
  import { createReferenceMatch, MATCH_LOOK_PREFIX } from '../lib/reference-match.svelte.js';
  import Spinner from '../atoms/Spinner.svelte';
  import RangeSlider from './RangeSlider.svelte';

  // The pane beside the edit in the side-by-side and reference views. The
  // native presenter draws its photo. The DOM keeps a copy of the reference
  // for while the presenter shows nothing (a photo switch, the compressed
  // route), and shows the cached before frame on the compressed route.
  let { image } = $props();
  let transform = $state('');
  let referenceUrl = $state(null);

  const reference = $derived(!!$manualEditStore.showReference);
  const referenceAsset = $derived($manualEditStore.referencePhoto?.assetId || null);
  const locked = $derived($manualEditStore.referenceLocked !== false);
  const { match, run: matchColour } = createReferenceMatch();
  // The open photo wears a matched look: its amount is the film's Intensity.
  const matched = $derived(($manualEditStore.adjustments?.look_pack || '').startsWith(MATCH_LOOK_PREFIX));
  const amount = $derived(Math.round(($manualEditStore.adjustments?.look_pack_amount ?? 1) * 100));

  function setAmount(value) {
    manualEdit.setAdjustmentsPath('look_pack_amount', value >= 100 ? null : value / 100);
  }

  $effect(() => {
    const assetId = reference ? referenceAsset : null;
    if (!assetId) {
      referenceUrl = null;
      return;
    }
    let live = true;
    libraryPreviewLarge(assetId, 'interactive', () => live)
      .then((url) => {
        if (live) referenceUrl = url || null;
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  $effect(() => {
    if (!$fallbackBaseline || reference || !image) return;
    let frame = 0;
    const tick = () => {
      transform = image.style.transform || '';
      frame = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(frame);
  });
</script>

<div class="manual-edit-preview-pane manual-edit-preview-compare-pane">
  {#if reference && referenceUrl}
    <img class="me-reference-still" src={referenceUrl} alt="" />
  {:else if $fallbackBaseline && !reference}
    <img class="me-compare-fallback" src={$fallbackBaseline} alt="" style:transform={transform} />
  {/if}
  <span class="me-compare-label">
    {reference ? t('manualEdit.chrome.compareReferenceLabel') : t('manualEdit.chrome.compareFull')}
  </span>
  {#if reference}
    <div class="me-reference-actions">
      <button
        type="button"
        class="me-reference-chip"
        disabled={match.busy || !referenceAsset}
        onclick={matchColour}
      >
        {#if match.busy}
          <Spinner size="var(--space-md)" />
        {:else}
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M8 2.2C6 4.8 4.2 6.9 4.2 9.2a3.8 3.8 0 007.6 0c0-2.3-1.8-4.4-3.8-7z" />
          </svg>
        {/if}
        <span>{t('manualEdit.chrome.colourMatch')}</span>
      </button>
      <button
        type="button"
        class="me-reference-chip me-reference-lock"
        class:locked
        aria-pressed={locked}
        aria-label={t(locked ? 'manualEdit.chrome.referenceUnlock' : 'manualEdit.chrome.referenceLock')}
        title={t(locked ? 'manualEdit.chrome.referenceUnlock' : 'manualEdit.chrome.referenceLock')}
        onclick={() => manualEdit.setReferenceLocked(!locked)}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <rect x="3.5" y="7.2" width="9" height="6.6" rx="1.2" />
          {#if locked}
            <path d="M5.6 7.2V5.2a2.4 2.4 0 014.8 0v2" />
          {:else}
            <path d="M5.6 7.2V5.2a2.4 2.4 0 014.6-1" />
          {/if}
        </svg>
        <span>{t(locked ? 'manualEdit.chrome.referenceLocked' : 'manualEdit.chrome.referenceFollows')}</span>
      </button>
    </div>
    {#if matched}
      <div class="me-reference-amount">
        <RangeSlider quiet label={t('manualEdit.stylePacks.intensity')} value={amount} suffix="%" oninput={setAmount} />
      </div>
    {/if}
  {/if}
</div>

<style>
  .manual-edit-preview-compare-pane {
    position: relative;
    overflow: hidden;
    pointer-events: none;
  }

  .me-compare-fallback,
  .me-reference-still {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
    transform-origin: 50% 50%;
  }

  /* While the native surface presents, it draws the reference itself. */
  :global(body.native-preview-presented) .me-reference-still {
    visibility: hidden;
  }

  .me-compare-label {
    position: absolute;
    top: var(--space-xs);
    left: var(--space-xs);
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg-soft);
    color: var(--overlay-chip-text);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
  }

  .me-reference-actions {
    position: absolute;
    top: var(--space-xs);
    right: var(--space-xs);
    display: flex;
    gap: var(--space-2xs);
  }

  .me-reference-amount {
    position: absolute;
    right: var(--space-xs);
    bottom: var(--space-xs);
    left: var(--space-xs);
    max-width: calc(var(--space-lg) * 10);
    margin-left: auto;
    padding: var(--space-2xs) var(--space-xs);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg-soft);
    color: var(--overlay-chip-text);
    pointer-events: auto;
  }

  .me-reference-chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2xs);
    min-height: var(--space-lg);
    padding: var(--space-3xs) var(--space-xs);
    border: 1px solid var(--overlay-chip-border);
    border-radius: var(--radius-sm);
    background: var(--overlay-chip-bg-soft);
    color: var(--overlay-chip-text);
    font: 600 var(--fs-2xs) / 1 var(--mono);
    letter-spacing: var(--track-snug);
    text-transform: uppercase;
    cursor: pointer;
    pointer-events: auto;
  }

  .me-reference-lock.locked {
    border-color: var(--primary-border);
    background: var(--primary-bg);
    color: var(--primary);
  }

  .me-reference-chip:hover:not(:disabled),
  .me-reference-chip:focus-visible {
    border-color: var(--primary);
    color: var(--primary);
    outline: none;
  }

  .me-reference-chip svg {
    width: var(--space-md);
    height: var(--space-md);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
