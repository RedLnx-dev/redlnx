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
  import { onDestroy } from 'svelte';
  import { fade } from 'svelte/transition';
  import Spinner from '../atoms/Spinner.svelte';
  import { applyAutoDevelop } from '../lib/auto-develop.js';
  import { autoOptions, autoState, toggleAutoOption } from '../lib/auto-options.svelte.js';
  import { isInverted, isScan } from '../lib/film-negative.svelte.js';
  import { t } from '../lib/i18n.js';
  import { registerShortcutHandler } from '../lib/shortcut-bridge.js';
  import { photoEdit } from '../lib/store-bridge.js';
  import { coreStore, onStylesData } from '../lib/styles-bridge.js';
  import { observeMotion } from '../motion/surface-kit.js';
  import { galleryStyles } from './MoodGallery.svelte';

  let { oncomplete = null } = $props();

  const FLASH_MS = 1500;
  const OPTIONS = [
    { key: 'straighten', morphKey: 'manualEdit.actions.autoGeometry', tipKey: 'manualEdit.actions.autoStraightenTip' },
    { key: 'crop', morphKey: 'manualEdit.actions.autoCrop', tipKey: 'manualEdit.actions.autoCropTip' },
    { key: 'wb', morphKey: 'manualEdit.actions.autoWb', tipKey: 'manualEdit.actions.autoWbTip' },
    { key: 'smart', morphKey: 'manualEdit.actions.autoSmart', tipKey: 'manualEdit.actions.autoSmartTip' },
  ];

  let stylesVersion = $state(0);
  $effect(() => onStylesData(() => (stylesVersion += 1)));

  let motionAllowed = $state(true);
  $effect(() => observeMotion((allowed) => (motionAllowed = allowed)));

  $effect(() => registerShortcutHandler('develop.autoDevelop', {
    enabled: () => !locked,
    run,
  }));

  let hovered = $state(null);
  let suppressedHover = $state(null);
  let flashed = $state(null);
  let flashedName = $state(null);
  let flashTimer = null;

  function clearFlash() {
    if (flashTimer !== null) {
      clearTimeout(flashTimer);
      flashTimer = null;
    }
    flashed = null;
    flashedName = null;
  }

  onDestroy(clearFlash);

  const hasPhoto = $derived(Boolean(photoEdit.photoPath && photoEdit.adjustments));
  const loading = $derived(Boolean(photoEdit.loading));
  // No white to balance in a finished picture, nor in silver film.
  const rendered = $derived(
    isInverted(photoEdit)
      ? photoEdit.adjustments.film_negative.stock !== 'Color'
      : Boolean(photoEdit.renderedSource) && !isScan(photoEdit),
  );
  const locked = $derived(!hasPhoto || loading || autoState.busy);

  // Smart is the photographer's own hand: trained Alter Ego styles once built,
  // or the onboarding "Your look" baseline right from day zero.
  const hasStyles = $derived.by(() => {
    void stylesVersion;
    return galleryStyles($coreStore.packs).alterego.length > 0;
  });
  const hasSmart = $derived(hasStyles || Boolean($coreStore.userProfile?.wizardCompleted));
  const smartOn = $derived(Boolean(autoOptions.smart && hasSmart));

  function optionDisabled(key) {
    if (locked) return true;
    if (key === 'wb') return rendered;
    if (key === 'smart') return !hasSmart;
    return false;
  }

  function optionPressed(key) {
    if (key === 'wb' && rendered) return false;
    if (key === 'smart' && !hasSmart) return false;
    return Boolean(autoOptions[key]);
  }

  function optionLabel(option) {
    if (option.key === 'smart' && !hasSmart) return t('manualEdit.stylePacks.empty');
    return t(option.tipKey);
  }

  const activePreviewKey = $derived(flashed ?? (hovered && hovered !== suppressedHover ? hovered : null));
  const activePreview = $derived(activePreviewKey ? OPTIONS.find((item) => item.key === activePreviewKey) ?? null : null);
  const displayLabel = $derived(
    flashedName ?? (activePreview ? t(activePreview.morphKey) : t('manualEdit.actions.autoEdit')),
  );
  const previewArmed = $derived(Boolean(activePreview && optionPressed(activePreview.key)));
  const fadeMs = $derived(motionAllowed ? (activePreview ? 160 : 320) : 0);

  async function run() {
    if (locked) return;
    clearFlash();
    hovered = null;
    suppressedHover = null;
    autoState.busy = true;
    try {
      const applied = await applyAutoDevelop({
        straighten: autoOptions.straighten,
        crop: autoOptions.crop,
        wb: autoOptions.wb && !rendered,
        smart: smartOn,
      });
      // The trained style Smart chose shows as the Smart option's flash.
      if (applied?.styleName) flash('smart', applied.styleName);
      if (applied) await oncomplete?.();
    } finally {
      autoState.busy = false;
    }
  }

  function flash(key, name = null) {
    clearFlash();
    flashed = key;
    flashedName = name;
    flashTimer = setTimeout(clearFlash, FLASH_MS);
  }

  function flashOption(key) {
    flash(key);
    suppressedHover = key;
  }

  function toggle(key) {
    if (optionDisabled(key)) return;
    toggleAutoOption(key);
    flashOption(key);
  }

  function enter(key) {
    if (flashed && flashed !== key) clearFlash();
    if (suppressedHover && suppressedHover !== key) suppressedHover = null;
    hovered = key;
  }

  function leave(key) {
    if (hovered === key) hovered = null;
    if (suppressedHover === key) suppressedHover = null;
  }
</script>

<div
  class="auto-bar"
  class:is-smart={smartOn}
  class:is-busy={autoState.busy}
  class:is-disabled={!hasPhoto || loading}
  role="group"
  aria-label={t('manualEdit.actions.autoEdit')}
>
  <button
    type="button"
    class="auto-trigger"
    class:is-preview={Boolean(activePreview)}
    class:is-preview-armed={previewArmed}
    disabled={locked}
    aria-busy={autoState.busy}
    onclick={run}
  >
    {#if autoState.busy}
      <span class="auto-spinner" aria-hidden="true"><Spinner size="var(--space-sm)" /></span>
    {/if}
    <span class="auto-label-slot">
      {#key displayLabel}
        <span class="auto-label" in:fade={{ duration: fadeMs }} out:fade={{ duration: fadeMs }}>
          {displayLabel}
        </span>
      {/key}
    </span>
  </button>

  <div class="auto-opts" role="group" aria-label={t('manualEdit.actions.autoOptions')}>
    {#each OPTIONS as option (option.key)}
      {@const disabled = optionDisabled(option.key)}
      {@const pressed = optionPressed(option.key)}
      <button
        type="button"
        class="auto-opt"
        aria-label={optionLabel(option)}
        aria-pressed={pressed}
        {disabled}
        onclick={() => toggle(option.key)}
        onpointerenter={() => enter(option.key)}
        onpointerleave={() => leave(option.key)}
        onfocus={() => enter(option.key)}
        onblur={() => leave(option.key)}
      >
        {#if option.key === 'straighten'}
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M8 2.2 13.8 8 8 13.8 2.2 8Z" />
            <path d="M5.2 8h5.6" />
            <circle cx="8" cy="8" r="1.1" fill="currentColor" stroke="none" />
          </svg>
        {:else if option.key === 'crop'}
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M2.5 6.5v-4h4M13.5 9.5v4h-4" stroke-linecap="square" />
            <path d="M5.5 10.5 10.5 5.5" />
            <circle cx="8" cy="8" r="1.3" fill="currentColor" stroke="none" />
          </svg>
        {:else if option.key === 'wb'}
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M2 5V2h3M11 2h3v3M14 11v3h-3M5 14H2v-3" stroke-opacity="0.55" stroke-linecap="square" />
            <path d="M8 4.2v7.6M4.2 8h7.6" stroke-linecap="square" />
          </svg>
        {:else}
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <path d="M4.1 11.9a5.5 5.5 0 1 1 7.8 0" />
            <path d="M8 8 11.1 4.9" />
            <circle cx="8" cy="8" r="1.2" fill="currentColor" stroke="none" />
          </svg>
        {/if}
      </button>
    {/each}
  </div>
</div>

<style>
  .auto-bar {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: stretch;
    min-width: 0;
    min-height: var(--space-xl);
    border: 1px solid var(--border-light);
    border-radius: var(--radius);
    background: var(--bg-input);
    overflow: hidden;
    transition:
      border-color var(--dur-fast) var(--ease-hover),
      opacity var(--dur-fast) var(--ease-hover);
  }
  .auto-bar.is-smart {
    border-color: var(--primary-border);
  }
  .auto-bar.is-disabled {
    opacity: 0.45;
  }

  .auto-trigger {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2xs);
    min-width: 0;
    padding: 0 var(--space-xs);
    border: 0;
    border-right: 1px solid var(--border);
    background: linear-gradient(
      115deg,
      var(--bg-input) 35%,
      color-mix(in srgb, var(--primary) 16%, var(--bg-input))
    );
    color: var(--text-bright);
    font: 700 var(--fs-xs) / 1 var(--mono);
    letter-spacing: var(--track-wide);
    text-transform: uppercase;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover);
  }
  .auto-bar.is-smart .auto-trigger {
    background: linear-gradient(
      115deg,
      color-mix(in srgb, var(--primary) 10%, var(--bg-input)),
      color-mix(in srgb, var(--primary) 26%, var(--bg-input))
    );
  }
  .auto-trigger:hover:not(:disabled) {
    background: linear-gradient(
      115deg,
      var(--surface-hover) 20%,
      color-mix(in srgb, var(--primary) 26%, var(--bg-input))
    );
  }
  .auto-trigger.is-preview {
    color: var(--text);
  }
  .auto-trigger.is-preview-armed {
    color: var(--primary);
  }
  .auto-trigger:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .auto-trigger:disabled {
    cursor: not-allowed;
  }

  .auto-label-slot {
    display: inline-grid;
    place-items: center;
    min-width: 0;
    overflow: hidden;
  }
  .auto-label {
    grid-area: 1 / 1;
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .auto-spinner {
    display: inline-flex;
    flex: none;
  }

  .auto-opts {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
    padding: var(--space-3xs);
  }

  .auto-opt {
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-hover),
      border-color var(--dur-fast) var(--ease-hover),
      color var(--dur-fast) var(--ease-hover);
  }
  .auto-opt:hover:not(:disabled) {
    background: var(--surface-hover);
    border-color: var(--border-light);
    color: var(--text-bright);
  }
  /* Active state: full 4-sided border, fill tint, and accented icon. */
  .auto-opt[aria-pressed='true'] {
    background: color-mix(in srgb, var(--primary) 16%, var(--bg-input));
    border-color: var(--primary-border);
    color: var(--primary);
  }
  .auto-opt[aria-pressed='true']:hover:not(:disabled) {
    background: color-mix(in srgb, var(--primary) 24%, var(--bg-input));
    color: var(--text-bright);
  }
  .auto-opt:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .auto-opt:disabled {
    opacity: 0.32;
    cursor: not-allowed;
  }
  .auto-opt svg {
    width: var(--space-sm);
    height: var(--space-sm);
    fill: none;
    stroke: currentColor;
    stroke-width: 1.45;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .auto-opt[aria-pressed='true'] svg {
    stroke-width: 1.75;
  }
</style>
