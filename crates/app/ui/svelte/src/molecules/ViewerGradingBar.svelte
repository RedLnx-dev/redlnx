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
  import GradingGlyph from '../atoms/GradingGlyph.svelte';
  import { showToast, t } from '../lib/library-bridge.js';
  import {
    GRADING_COLORS,
    GRADING_SHORTCUTS,
    gradingChange,
    queueViewerGrading,
    toggledGrading,
  } from '../lib/library/library-grading.js';
  import { keyboardCaptured, registerShortcutHandler } from '../lib/shortcut-bridge.js';

  let { asset } = $props();

  const STARS = [1, 2, 3, 4, 5];
  const COLORS = GRADING_COLORS.filter((color) => color.value > 0);
  const FLAGS = [
    { value: 1, labelKey: 'catalog.gradingPick' },
    { value: -1, labelKey: 'catalog.gradingReject' },
  ];

  let root = $state(null);
  let hoverStars = $state(0);

  const rating = $derived(Number(asset?.rating || 0));
  const color = $derived(Number(asset?.color_label || 0));
  const flag = $derived(asset?.pick ? 1 : asset?.reject ? -1 : 0);
  const shownStars = $derived(hoverStars || rating);

  async function grade(kind, value) {
    if (!asset) return;
    try {
      await queueViewerGrading(asset, gradingChange(kind, value));
    } catch (failure) {
      showToast(String(failure), 'error', { persistent: true });
    }
  }

  $effect(() => {
    const cleanups = GRADING_SHORTCUTS.map(([id, kind, value]) => registerShortcutHandler(id, {
      when: () => Boolean(root) && !keyboardCaptured(root),
      enabled: () => Boolean(asset),
      run: () => grade(kind, toggledGrading([asset], gradingChange(kind, value)).value),
    }));
    return () => cleanups.forEach((cleanup) => cleanup());
  });
</script>

<div class="grade-bar" bind:this={root} role="group" aria-label={t('catalog.gradingPhoto')}>
  <div class="grade-group" role="group" aria-label={t('catalog.gradingFlags')}>
    {#each FLAGS as item (item.value)}
      <button
        type="button"
        class="grade-flag"
        class:active={flag === item.value}
        class:reject={item.value === -1}
        aria-pressed={flag === item.value}
        aria-label={t(item.labelKey)}
        onclick={() => grade('flag', flag === item.value ? 0 : item.value)}
      >
        <GradingGlyph kind="flag" value={item.value} size={14} />
      </button>
    {/each}
  </div>

  <div
    class="grade-group grade-stars"
    role="group"
    aria-label={t('catalog.gradingRatings')}
    onpointerleave={() => (hoverStars = 0)}
  >
    {#each STARS as value (value)}
      <button
        type="button"
        class="grade-star"
        class:active={shownStars >= value}
        aria-pressed={rating >= value}
        aria-label={t('catalog.gradingRating', { stars: value })}
        onpointerenter={() => (hoverStars = value)}
        onclick={() => grade('rating', rating === value ? 0 : value)}
      >
        <GradingGlyph kind="rating" value={shownStars >= value ? 1 : 0} size={15} />
      </button>
    {/each}
  </div>

  <div class="grade-group" role="group" aria-label={t('catalog.gradingColors')}>
    {#each COLORS as item (item.value)}
      <button
        type="button"
        class="grade-color"
        class:active={color === item.value}
        aria-pressed={color === item.value}
        aria-label={t('catalog.gradingColor', { name: item.name })}
        onclick={() => grade('color', color === item.value ? 0 : item.value)}
      >
        <span class="grade-swatch" style:background={item.token}></span>
      </button>
    {/each}
  </div>
</div>

<style>
  .grade-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: var(--space-md);
    padding: var(--space-2xs) var(--space-md);
    background: var(--bg-elevated);
  }

  .grade-group {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3xs);
  }

  .grade-stars {
    gap: 0;
  }

  button {
    display: grid;
    place-items: center;
    width: var(--space-lg);
    height: var(--space-lg);
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--text-muted);
    cursor: pointer;
  }

  button:hover:enabled,
  button:focus-visible {
    color: var(--text-bright);
    border-color: var(--border-light);
    outline: none;
  }

  button:disabled {
    cursor: default;
  }

  .grade-star.active,
  .grade-flag.active {
    color: var(--primary);
  }

  .grade-flag.reject.active {
    color: var(--error);
  }

  .grade-swatch {
    width: var(--space-sm);
    height: var(--space-sm);
    border-radius: var(--radius-pill);
    opacity: 0.55;
  }

  .grade-color.active .grade-swatch,
  .grade-color:hover .grade-swatch {
    opacity: 1;
  }

  .grade-color.active {
    border-color: var(--border-light);
  }
</style>
